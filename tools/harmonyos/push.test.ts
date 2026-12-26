import { afterEach, expect, mock, spyOn, test } from 'bun:test';
import { generateKeyPairSync } from 'node:crypto';
import { chmodSync, mkdtempSync, readFileSync, renameSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { startGateway } from './push';

const host = 'push.example.invalid:8443';
const config = { clientId: '987', origin: 'https://' + host };
const { privateKey } = generateKeyPairSync('rsa', { modulusLength: 2048 });
const account = {
  project_id: '1234567890123456789', key_id: 'test-key', sub_account: 'test-account',
  private_key: privateKey.export({ format: 'pem', type: 'pkcs8' }).toString(),
};
const registration = {
  platform: 'harmonyos', env: 'production', bundle: 'io.github.xxxxzb.tern', alert_token: 'local-token',
};
const localFetch = globalThis.fetch;

function fixture(options = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'tern-push-'));
  const write = (name: string, value: unknown) =>
    writeFileSync(join(dir, name), JSON.stringify(value), { mode: 0o600 });
  write('config.json', { ...config, ...options });
  write('service-account.json', account);
  return {
    dir, write, start: () => startGateway(dir, 0),
    [Symbol.dispose]: () => rmSync(dir, { recursive: true, force: true }),
  };
}

function post(url: URL, path: string, body: unknown, headers: Record<string, string> = {}, ca?: string) {
  return localFetch(new URL('/v1/' + path, url), {
    method: 'POST', headers: { host, 'Content-Type': 'application/json', ...headers }, body: JSON.stringify(body),
    tls: ca ? { ca } : undefined,
  });
}

afterEach(() => mock.restore());

test('registers over loopback, persists a grant and signs send and revoke for the configured Huawei IDs', async () => {
  using files = fixture({ category: 'TEST', language: 'zh-Hans', testMessage: true, projectId: '999', bundle: 'other' });
  const huawei = spyOn(globalThis, 'fetch')
    .mockResolvedValueOnce(Response.json({ code: '80000000' }))
    .mockResolvedValueOnce(Response.json({ code: '80000000' }))
    .mockResolvedValue(new Response('private upstream data', { status: 500 }));
  let grant: string;
  let secret: string;
  {
    await using gateway = files.start();
    expect(gateway.url.hostname).toBe('127.0.0.1');
    expect((await post(gateway.url, 'devices', { ...registration, bundle: 'other' })).status).toBe(422);
    const registered = await post(gateway.url, 'devices', registration);
    expect(registered.status).toBe(201);
    const device = await registered.json();
    const issued = await post(gateway.url, `devices/${device.device}/grants`, {}, {
      authorization: 'Bearer ' + device.secret,
    });
    expect(issued.status).toBe(201);
    ({ grant, secret } = await issued.json());
    expect(statSync(join(files.dir, 'push.sqlite')).mode & 0o777).toBe(0o600);
  }
  await using gateway = files.start();
  const notify = (kind: string) => post(gateway.url, `grants/${grant}/notify`, {
    id: grant + '.pane-42', kind, priority: 'normal', ttl_s: 60, sealed: Buffer.alloc(40).toString('base64url'),
  }, { authorization: 'Bearer ' + secret });
  expect((await notify('finished')).status).toBe(204);
  expect((await notify('clear')).status).toBe(204);
  const [[send, sent], [revoke, cleared]] = huawei.mock.calls;
  expect(send).toBe('https://push-api.cloud.huawei.com/v3/1234567890123456789/messages:send');
  expect(revoke).toBe('https://push-api.cloud.huawei.com/v1/987/messages:revoke');
  for (const request of [sent, cleared]) {
    expect(new Headers(request?.headers).get('authorization')).toMatch(/^Bearer [\w-]+\.[\w-]+\.[\w-]+$/);
  }
  const message = JSON.parse(String(sent?.body));
  expect(message.target.token).toEqual(['local-token']);
  expect(message.payload.notification.category).toBe('TEST');
  expect(message.payload.notification.body).toBe('本轮任务已完成');
  expect(JSON.parse(String(cleared?.body))).toEqual({
    token: ['local-token'], notifyId: message.payload.notification.notifyId,
  });
  const failed = await notify('finished');
  expect(failed.status).toBe(503);
  expect(await failed.text()).toBe('');
});

test('requires the HTTPS authority, rejects browser requests and caps the HTTP body at 8192 bytes', async () => {
  using files = fixture();
  await using gateway = files.start();
  const denied: Record<string, string>[] = [
    { host: '127.0.0.1', 'x-forwarded-host': host }, { host: 'push.example.invalid' },
    { host: host + '.invalid' }, { origin: config.origin }, { origin: 'null' },
    { 'sec-fetch-site': 'same-origin' }, { 'sec-fetch-mode': 'cors' },
  ];
  for (const headers of denied) {
    const rejected = await post(gateway.url, 'devices', registration, headers);
    expect(rejected.status).toBe(403);
    expect(await rejected.text()).toBe('');
  }
  const body = { ...registration, padding: '' };
  body.padding = 'a'.repeat(8192 - JSON.stringify(body).length);
  expect((await post(gateway.url, 'devices', body)).status).toBe(201);
  body.padding += 'a';
  const tooLarge = await post(gateway.url, 'devices', body);
  expect(tooLarge.status).toBe(413);
  expect(await tooLarge.text()).toBe('');
});

test('creates a private directory and refuses exposed files or symlinks before listening', async () => {
  using files = fixture();
  const empty = join(files.dir, 'empty');
  expect(() => startGateway(empty, 0)).toThrow();
  expect(statSync(empty).mode & 0o777).toBe(0o700);
  chmodSync(files.dir, 0o755);
  expect(files.start).toThrow();
  chmodSync(files.dir, 0o700);
  writeFileSync(join(files.dir, 'push.sqlite'), '', { mode: 0o600 });
  for (const name of ['config.json', 'service-account.json', 'push.sqlite']) {
    const path = join(files.dir, name);
    chmodSync(path, 0o644);
    expect(files.start).toThrow();
    chmodSync(path, 0o600);
    renameSync(path, path + '.real');
    symlinkSync(path + '.real', path);
    expect(files.start).toThrow();
    renameSync(path + '.real', path);
  }
  await using gateway = files.start();
  expect((await post(gateway.url, 'devices', registration)).status).toBe(201);
});

test('rejects invalid configuration or credentials before opening a listener', () => {
  using files = fixture();
  for (const fields of [
    { origin: 'http://push.invalid' }, { origin: 'https://user@push.invalid' }, { origin: 'https://push.invalid/v1' },
    { origin: 'https://push.invalid?x' }, { origin: 'https://push.invalid#x' }, { origin: 'https://:' },
    { clientId: 987 }, { clientId: 'bad' }, { category: '' }, { testMessage: 'false' }, { language: 'bad' },
    { port: 0 }, { port: 65536 }, { port: 1.5 }, { port: '18741' },
  ]) {
    files.write('config.json', { ...config, ...fields });
    expect(files.start).toThrow();
  }
  files.write('config.json', config);
  files.write('service-account.json', { ...account, project_id: 'bad' });
  expect(files.start).toThrow();
});

const tailnetHost = '100.64.0.0:8443';
const localHost = '127.0.0.1:18741';
const privateConfig = { ...config, privateTailnet: true, origin: 'https://' + tailnetHost, deviceIp: '100.88.0.2' };
const serve = Bun.serve;

function certificate(dir: string) {
  writeFileSync(join(dir, 'openssl.cnf'), `[req]
distinguished_name=dn
prompt=no
x509_extensions=ext
[dn]
CN=localhost
[ext]
subjectAltName=IP:127.0.0.1,IP:100.64.0.0
`);
  const result = Bun.spawnSync([
    'openssl', 'req', '-new', '-x509', '-nodes', '-newkey', 'rsa:2048', '-days', '1',
    '-config', 'openssl.cnf', '-keyout', 'server.key', '-out', 'server.crt',
  ], { cwd: dir });
  if (result.exitCode !== 0) throw new Error(`openssl: ${result.signalCode ?? result.exitCode} ${result.stderr}`);
  for (const name of ['server.crt', 'server.key']) chmodSync(join(dir, name), 0o600);
  return readFileSync(join(dir, 'server.crt'), 'utf8');
}

function loopbackListeners(peer?: string) {
  const urls: URL[] = [];
  const bindings: string[] = [];
  spyOn(Bun, 'serve').mockImplementation(options => {
    bindings.push(`${options.hostname}:${options.port}`);
    const listener = serve({ ...options, unix: undefined, hostname: '127.0.0.1', port: 0 });
    if (peer && options.tls) spyOn(listener, 'requestIP').mockReturnValue({ address: peer, family: 'IPv4', port: 54321 });
    urls.push(listener.url);
    return listener;
  });
  return { bindings, urls };
}

test('private TLS manages devices, only the Mac loopback can notify using the same grant', async () => {
  using files = fixture(privateConfig);
  const ca = certificate(files.dir);
  const { bindings, urls } = loopbackListeners(privateConfig.deviceIp);
  const huawei = spyOn(globalThis, 'fetch').mockResolvedValue(Response.json({ code: '80000000' }));
  await using gateway = files.start();
  expect(bindings).toEqual([localHost, tailnetHost]);
  const [local, tls] = urls;
  expect(gateway.url.href).toBe(local.href);
  expect(local.protocol).toBe('http:');
  expect(tls.protocol).toBe('https:');
  for (const wrong of [localHost, '100.64.0.0']) {
    expect((await post(tls, 'devices', registration, { host: wrong }, ca)).status).toBe(403);
  }
  expect((await post(tls, 'devices', registration, { host: tailnetHost, origin: 'null' }, ca)).status).toBe(403);
  expect((await post(local, 'devices', registration, { host: localHost })).status).toBe(404);
  const registered = await post(tls, 'devices', registration, { host: tailnetHost }, ca);
  expect(registered.status).toBe(201);
  const device = await registered.json();
  const grants = `devices/${device.device}/grants`;
  const bearer = { authorization: 'Bearer ' + device.secret };
  expect((await post(local, grants, {}, { host: localHost, ...bearer })).status).toBe(404);
  const issued = await post(tls, grants, {}, { host: tailnetHost, ...bearer }, ca);
  expect(issued.status).toBe(201);
  const { grant, secret } = await issued.json();
  const notify = `grants/${grant}/notify`;
  const message = {
    id: grant + '.pane-42', kind: 'finished', priority: 'normal', ttl_s: 60, sealed: Buffer.alloc(40).toString('base64url'),
  };
  const auth = { authorization: 'Bearer ' + secret };
  expect((await post(tls, notify, message, { host: tailnetHost, ...auth }, ca)).status).toBe(404);
  for (const wrong of [tailnetHost, 'localhost:18741', '127.0.0.1']) {
    expect((await post(local, notify, message, { host: wrong, ...auth })).status).toBe(403);
  }
  expect((await post(local, notify, message, { host: localHost, origin: 'null', ...auth })).status).toBe(403);
  expect(huawei).not.toHaveBeenCalled();
  expect((await post(local, notify, message, { host: localHost, ...auth })).status).toBe(204);
  expect(huawei).toHaveBeenCalledTimes(1);
});

test('private TLS rejects other peers even when they claim the phone address', async () => {
  using files = fixture(privateConfig);
  const ca = certificate(files.dir);
  const { urls } = loopbackListeners();
  await using gateway = files.start();
  const headers = { host: tailnetHost, 'x-forwarded-for': privateConfig.deviceIp };
  expect((await post(urls[1], 'devices', registration, headers, ca)).status).toBe(403);
});

test('private mode rejects noncanonical IPs, other ranges, ports and unsafe certificate files before binding', () => {
  using files = fixture(privateConfig);
  certificate(files.dir);
  const bind = spyOn(Bun, 'serve').mockImplementation(() => { throw new Error('unexpected listener'); });
  for (const origin of [
    'https://100.63.255.255:8443', 'https://100.128.0.0:8443', 'https://101.64.0.1:8443',
    'https://100.64.1:8443', 'https://100.64.00.1:8443', 'https://100.64.0.1.example:8443',
    'https://[::ffff:100.64.0.1]:8443', 'https://100.64.0.1', 'https://100.64.0.1:8444',
    'http://100.64.0.1:8443', 'https://user@100.64.0.1:8443', 'https://100.64.0.1:8443/v1',
  ]) {
    files.write('config.json', { ...privateConfig, origin });
    expect(files.start).toThrow();
  }
  for (const fields of [
    { privateTailnet: 'true' }, { port: 18742 }, { deviceIp: undefined },
    { deviceIp: '127.0.0.1' }, { deviceIp: new URL(privateConfig.origin).hostname },
  ]) {
    files.write('config.json', { ...privateConfig, ...fields });
    expect(files.start).toThrow();
  }
  files.write('config.json', privateConfig);
  for (const name of ['server.crt', 'server.key']) {
    const path = join(files.dir, name);
    chmodSync(path, 0o644);
    expect(files.start).toThrow();
    chmodSync(path, 0o600);
  }
  expect(bind).not.toHaveBeenCalled();
});

test('a failed TLS startup releases the HTTP listener and a clean shutdown releases both ports', async () => {
  using files = fixture({ ...privateConfig, port: 18741, origin: 'https://100.127.255.255:8443' });
  const { bindings, urls } = loopbackListeners();
  files.write('server.crt', 'invalid');
  files.write('server.key', 'invalid');
  expect(files.start).toThrow();
  expect(bindings).toEqual([localHost, '100.127.255.255:8443']);
  expect(urls.length).toBe(1);
  const recovered = serve({ hostname: '127.0.0.1', port: Number(urls[0].port), fetch: () => new Response() });
  await recovered.stop(true);
  certificate(files.dir);
  const gateway = files.start();
  await gateway[Symbol.asyncDispose]();
  expect(urls.length).toBe(3);
  for (const url of urls.slice(1)) {
    const rebound = serve({ hostname: '127.0.0.1', port: Number(url.port), fetch: () => new Response() });
    await rebound.stop(true);
  }
});
