import { Database } from 'bun:sqlite';
import { afterEach, expect, setSystemTime, test } from 'bun:test';
import { createHandler } from './push-server';

const provider = { bundle: 'org.example.tern', category: 'TEST', projectId: '123', clientId: '456' };
const registration = { platform: 'harmonyos', env: 'production', bundle: provider.bundle, alert_token: 'first' };
const sealed = Buffer.alloc(80, 7).toString('base64url');
type Device = { device: string; secret: string };
type Grant = { grant: string; secret: string };

function gateway(send = async () => Response.json({ code: '80000000' }), db = new Database(':memory:')) {
  const sent: string[] = [];
  const handler = createHandler(db, provider, async (_, __, body) => {
    sent.push(body);
    return send();
  });
  function call(method: string, path: string, secret?: string, body?: unknown) {
    const headers = new Headers({ 'Content-Type': 'application/json' });
    if (secret) headers.set('Authorization', 'Bearer ' + secret);
    return handler(new Request('http://localhost/v1/' + path, { method, headers, body: JSON.stringify(body) }));
  }
  async function register(token = 'first'): Promise<Device> {
    const r = await call('POST', 'devices', undefined, { ...registration, alert_token: token });
    expect(r.status).toBe(201);
    return r.json();
  }
  async function mint(d: Device): Promise<Grant> {
    const r = await call('POST', `devices/${d.device}/grants`, d.secret, {});
    expect(r.status).toBe(201);
    return r.json();
  }
  function notify(g: Grant, fields = {}) {
    return call('POST', `grants/${g.grant}/notify`, g.secret, {
      id: g.grant + '.pane-42', kind: 'needs-you', priority: 'high', ttl_s: 3600, sealed, ...fields,
    });
  }
  return { db, handler, sent, call, register, mint, notify, [Symbol.dispose]: () => db.close() };
}

afterEach(() => setSystemTime());

test('v1 credentials survive a restart without storing bearer secrets, clear targets the rotated token', async () => {
  using api = gateway();
  const d = await api.register();
  const g = await api.mint(d);
  for (const [value, size] of [[d.device, 16], [d.secret, 32], [g.grant, 16], [g.secret, 32]] as const) {
    const bytes = Buffer.from(value, 'base64url');
    expect(bytes.length).toBe(size);
    expect(bytes.toString('base64url')).toBe(value);
  }
  const file = api.db.serialize();
  for (const { secret } of [d, g]) {
    expect(file.includes(secret)).toBe(false);
    expect(file.includes(Buffer.from(secret, 'base64url'))).toBe(false);
  }
  expect((await api.notify(g)).status).toBe(204);
  expect(JSON.parse(api.sent[0]).target.token).toEqual(['first']);
  expect(api.sent[0]).not.toContain(sealed);
  expect((await api.call('PUT', 'devices/' + d.device, d.secret, { alert_token: 'second' })).status).toBe(204);
  using restart = gateway(undefined, Database.deserialize(api.db.serialize()));
  const clear = await restart.notify(g, { kind: 'clear', priority: 'normal', ttl_s: 3599 });
  expect(clear.status).toBe(204);
  const notifyId = JSON.parse(api.sent[0]).payload.notification.notifyId;
  expect(JSON.parse(restart.sent[0])).toEqual({ token: ['second'], notifyId });
});

test('reconnecting keeps the same route for a live grant without reviving expired or revoked ones', async () => {
  using api = gateway();
  const now = Date.now();
  setSystemTime(now);
  const d = await api.register();
  const other = await api.register('other');
  const live = await api.mint(d);
  const stale = await api.mint(d);
  const renew = (owner: Device, g: Grant, secret = owner.secret) =>
    api.call('PUT', `devices/${owner.device}/grants/${g.grant}`, secret, {});
  setSystemTime(now + 100 * 86_400_000);
  expect((await renew(d, live, live.secret)).status).toBe(401);
  expect((await renew(other, stale)).status).toBe(410);
  expect((await renew(d, live)).status).toBe(204);
  setSystemTime(now + 181 * 86_400_000);
  expect((await renew(d, stale)).status).toBe(410);
  expect((await api.notify(live)).status).toBe(204);
  await api.call('DELETE', `devices/${d.device}/grants/${live.grant}`, d.secret);
  expect((await renew(d, live)).status).toBe(410);
  expect((await api.notify(live)).status).toBe(404);
});

test('device and grant bearers are separate, revocation is scoped, unregister cascades', async () => {
  using api = gateway();
  const d = await api.register();
  const other = await api.register('other');
  const g = await api.mint(d);
  const sibling = await api.mint(d);
  const path = 'devices/' + d.device;
  expect((await api.call('POST', path + '/grants', undefined, {})).status).toBe(401);
  expect((await api.call('DELETE', path, g.secret)).status).toBe(401);
  expect((await api.call('PUT', path, other.secret, { alert_token: 'other' })).status).toBe(401);
  expect((await api.notify({ ...g, secret: d.secret })).status).toBe(401);
  expect((await api.notify({ ...g, secret: sibling.secret })).status).toBe(401);
  await api.call('DELETE', `devices/${other.device}/grants/${g.grant}`, other.secret);
  expect((await api.notify(g)).status).toBe(204);
  expect((await api.call('DELETE', path + '/grants/' + g.grant, d.secret)).status).toBe(204);
  expect((await api.notify(g)).status).toBe(404);
  expect((await api.notify(sibling)).status).toBe(204);
  expect((await api.call('DELETE', path, d.secret)).status).toBe(204);
  expect((await api.notify(sibling)).status).toBe(404);
  expect(api.sent).toHaveLength(2);
});

test.each(['rotate', 'revoke'])('a delayed invalid-token response respects %s during delivery', async action => {
  const started = Promise.withResolvers<void>();
  const reply = Promise.withResolvers<Response>();
  using api = gateway(async () => {
    if (api.sent.length > 1) return Response.json({ code: '80000000' });
    started.resolve();
    return reply.promise;
  });
  const d = await api.register();
  const g = await api.mint(d);
  const sibling = await api.mint(d);
  const pending = api.notify(g);
  await started.promise;
  const rotate = action === 'rotate';
  const change = rotate
    ? await api.call('PUT', 'devices/' + d.device, d.secret, { alert_token: 'second' })
    : await api.call('DELETE', `devices/${d.device}/grants/${g.grant}`, d.secret);
  expect(change.status).toBe(204);
  reply.resolve(Response.json({ code: '80300007' }));
  expect((await pending).status).toBe(rotate ? 503 : 404);
  expect((await api.notify(rotate ? g : sibling)).status).toBe(204);
  expect(api.sent.map(body => JSON.parse(body).target.token)).toEqual([['first'], [rotate ? 'second' : 'first']]);
});

test('provider throttling and outages keep the grant, a dead token removes all its grants', async () => {
  const replies = [new Response(null, { status: 429 }), new Response(null, { status: 500 }),
    Response.json({ code: '80300007' })];
  using api = gateway(async () => replies.shift()!);
  const d = await api.register();
  const g = await api.mint(d);
  const sibling = await api.mint(d);
  const slow = await api.notify(g);
  expect(slow.status).toBe(429);
  expect(Number(slow.headers.get('retry-after'))).toBeGreaterThan(0);
  expect((await api.notify(g)).status).toBe(503);
  expect((await api.notify(g)).status).toBe(410);
  expect((await api.notify(sibling)).status).toBe(404);
  expect((await api.call('POST', `devices/${d.device}/grants`, d.secret, {})).status).toBe(404);
  expect(api.sent).toHaveLength(3);
});

test('rejects bad device fields, oversized streams and invalid host payloads before delivery', async () => {
  using api = gateway();
  for (const patch of [{ platform: 'ios' }, { env: 'sandbox' }, { bundle: 'other' },
    { alert_token: '' }, { alert_token: 'a\0b' }, { alert_token: 'x'.repeat(4097) }]) {
    expect((await api.call('POST', 'devices', undefined, { ...registration, ...patch })).status).toBe(422);
  }
  const headers = { 'Content-Type': 'application/json' };
  const stream = new ReadableStream({
    start(controller) {
      controller.enqueue(new Uint8Array(6000));
      controller.enqueue(new Uint8Array(6000));
      controller.close();
    },
  });
  const post = (body: BodyInit) => api.handler(new Request('http://localhost/v1/devices', { method: 'POST', headers, body }));
  expect((await post(stream)).status).toBe(413);
  expect((await post('{')).status).toBe(400);
  const g = await api.mint(await api.register());
  for (const fields of [{ id: 'A'.repeat(22) + '.pane-1' }, { id: g.grant + '.pane-0' }, { kind: 'activity' },
    { ttl_s: 0 }, { ttl_s: 3601 }, { ttl_s: 1.1 }, { priority: 'normal' }, { sealed: '***' }, { sealed: null }]) {
    expect((await api.notify(g, fields)).status).toBe(400);
  }
  expect((await api.notify(g, { sealed: Buffer.alloc(2561).toString('base64url') })).status).toBe(413);
  expect(api.sent).toHaveLength(0);
  expect((await api.notify(g, { sealed: Buffer.alloc(2560).toString('base64url') })).status).toBe(204);
});

test('throttling resets and inactive grants expire independently', async () => {
  const now = Date.now();
  setSystemTime(now);
  using api = gateway();
  const d = await api.register();
  const g = await api.mint(d);
  const idle = await api.mint(d);
  for (let i = 0; i < 60; i++) expect((await api.notify(g)).status).toBe(204);
  const slow = await api.notify(g);
  expect(slow.status).toBe(429);
  expect(slow.headers.get('retry-after')).toBe('60');
  expect(api.sent).toHaveLength(60);
  setSystemTime(now + 100 * 86_400_000);
  expect((await api.notify(g)).status).toBe(204);
  setSystemTime(now + 181 * 86_400_000);
  expect((await api.notify(idle)).status).toBe(410);
  expect((await api.notify(g)).status).toBe(204);
  expect(api.sent).toHaveLength(62);
});

test('registration and grant quotas recover after the rate window, revocation and device expiry', async () => {
  const now = Date.now();
  setSystemTime(now);
  using api = gateway();
  const d = await api.register();
  for (let i = 1; i < 12; i++) await api.register(String(i));
  expect((await api.call('POST', 'devices', undefined, registration)).status).toBe(429);
  setSystemTime(now + 60_000);
  await api.register('new');
  const g = await api.mint(d);
  for (let i = 1; i < 32; i++) await api.mint(d);
  const path = `devices/${d.device}/grants`;
  expect((await api.call('POST', path, d.secret, {})).status).toBe(409);
  expect((await api.call('DELETE', path + '/' + g.grant, d.secret)).status).toBe(204);
  const next = await api.mint(d);
  setSystemTime(now + 181 * 86_400_000);
  expect((await api.call('POST', path, d.secret, {})).status).toBe(410);
  await api.register('fresh');
  expect((await api.notify(next)).status).toBe(404);
});
