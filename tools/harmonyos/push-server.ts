import type { Database } from 'bun:sqlite';
import { createHash, randomBytes, timingSafeEqual } from 'node:crypto';
import { deliverHarmony } from './push-gateway';

type Notice = Parameters<typeof deliverHarmony>[3];
type Credential = { digest: Uint8Array; expires: number };
type Target = Credential & { device: string; bundle: string; alert_token: string; revision: number };
const maxBody = 8192;
const lifetime = 180 * 86_400_000;

function status(code: number, retry = 5): Response {
  return new Response(null, { status: code, headers: code === 429 ? { 'Retry-After': String(retry) } : {} });
}

async function read(req: Request): Promise<Record<string, unknown> | Response> {
  if (Number(req.headers.get('content-length')) > maxBody) return status(413);
  if (!req.body || !/^application\/json(?:;|$)/i.test(req.headers.get('content-type') ?? '')) return status(400);
  try {
    const bytes = new Uint8Array(maxBody);
    let size = 0;
    for await (const chunk of req.body) {
      if (size + chunk.length > maxBody) return status(413);
      bytes.set(chunk, size);
      size += chunk.length;
    }
    const body = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes.subarray(0, size)));
    return body && typeof body === 'object' && !Array.isArray(body) ? body : status(400);
  } catch {
    return status(400);
  }
}

function validToken(token: unknown): token is string {
  return typeof token === 'string' && /^[!-~]{1,4096}$/.test(token);
}

function notice(body: Record<string, unknown>): Notice | Response {
  const { id, kind, priority, ttl_s, sealed } = body;
  if (typeof id !== 'string' || typeof sealed !== 'string' || typeof ttl_s !== 'number' ||
      (kind !== 'needs-you' && kind !== 'finished' && kind !== 'failed' && kind !== 'clear') ||
      priority !== (kind === 'needs-you' ? 'high' : 'normal') ||
      ttl_s > (kind === 'needs-you' || kind === 'clear' ? 3600 : 600)) return status(400);
  const bytes = Buffer.from(sealed, 'base64url');
  if (bytes.length > 2560) return status(413);
  if (bytes.length < 28 || bytes.toString('base64url') !== sealed) return status(400);
  return { id, kind, ttl_s, sealed };
}

function digest(secret: string) {
  return createHash('sha256').update(secret).digest();
}

function issue(key: 'device' | 'grant', insert: (id: string, hash: Uint8Array) => void) {
  const id = randomBytes(16).toString('base64url');
  const secret = randomBytes(32).toString('base64url');
  insert(id, digest(secret));
  return Response.json({ [key]: id, secret }, { status: 201, headers: { 'Cache-Control': 'no-store' } });
}

export function createHandler(
  db: Database, provider: Parameters<typeof deliverHarmony>[0], sendAuthorized: Parameters<typeof deliverHarmony>[4],
): (req: Request) => Promise<Response> {
  db.exec(`
    PRAGMA foreign_keys = ON;
    CREATE TABLE IF NOT EXISTS devices (
      id TEXT PRIMARY KEY, digest BLOB NOT NULL, expires INTEGER NOT NULL,
      bundle TEXT NOT NULL, alert_token TEXT NOT NULL, revision INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE IF NOT EXISTS grants (
      id TEXT PRIMARY KEY, digest BLOB NOT NULL, expires INTEGER NOT NULL,
      device TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE
    );
    CREATE INDEX IF NOT EXISTS grants_device ON grants(device);
  `);
  const target = db.query<Target, [string]>(`
    SELECT g.digest, min(g.expires, d.expires) AS expires, g.device, d.bundle, d.alert_token, d.revision
    FROM grants g JOIN devices d ON d.id = g.device WHERE g.id = ?
  `);
  const finish = db.transaction((grant: string, revision: number, code: number) => {
    const row = target.get(grant);
    if (!row) return 404;
    const now = Date.now();
    if (row.expires <= now) return 410;
    // A stale 410 would make the host forget a grant that now has a fresh token.
    if (row.revision !== revision) return 503;
    if (code === 410) {
      db.query('DELETE FROM devices WHERE id = ?').run(row.device);
    } else {
      db.query('UPDATE grants SET expires = ? WHERE id = ?').run(now + lifetime, grant);
      db.query('UPDATE devices SET expires = ? WHERE id = ?').run(now + lifetime, row.device);
    }
    return code;
  });
  const counts = new Map<string, number>();
  let reset = 0;
  let active = 0;
  function limited(key: string, max: number) {
    const now = Date.now();
    if (now >= reset) {
      counts.clear();
      reset = now + 60_000;
    }
    const used = counts.get(key) ?? 0;
    if (used >= max) return status(429, Math.ceil((reset - now) / 1000));
    counts.set(key, used + 1);
  }

  return async (req) => {
    if (active >= 32) return status(429);
    const busy = limited('all', 600);
    if (busy) return busy;
    active++;
    try {
      const path = new URL(req.url).pathname;
      const register = req.method === 'POST' && path === '/v1/devices';
      const grant = req.method === 'POST' && /^\/v1\/grants\/([\w-]{22})\/notify$/.exec(path)?.[1];
      const device = /^\/v1\/devices\/([\w-]{22})(\/grants(?:\/([\w-]{22}))?)?$/.exec(path);
      if (!register && !grant && !device) return status(404);
      const secret = /^Bearer ([\w-]{43})$/i.exec(req.headers.get('authorization') ?? '')?.[1];
      if (!register && !secret) return status(401);
      const body: Record<string, unknown> | Response = req.method === 'DELETE' ? {} : await read(req);
      if (body instanceof Response) return body;
      const now = Date.now();
      const expires = now + lifetime;
      const token = body.alert_token;
      if (register) {
        if (body.platform !== 'harmonyos' || body.env !== 'production' ||
            !provider.bundle || body.bundle !== provider.bundle || !validToken(token)) return status(422);
        const limit = limited('register', 12);
        if (limit) return limit;
        db.query('DELETE FROM devices WHERE expires <= ?').run(now);
        if (db.query('SELECT 1 FROM devices LIMIT 1 OFFSET 255').get()) return status(503);
        return issue('device', (id, hash) => db.query(
          'INSERT INTO devices(id, digest, expires, bundle, alert_token) VALUES (?, ?, ?, ?, ?)',
        ).run(id, hash, expires, provider.bundle, token));
      }

      const hash = digest(secret!);
      if (grant) {
        const row = target.get(grant);
        if (!row) return status(404);
        if (!timingSafeEqual(row.digest, hash)) return status(401);
        if (row.expires <= now) return status(410);
        const message = notice(body);
        if (message instanceof Response) return message;
        const limit = limited(grant, 60);
        if (limit) return limit;
        const code = await deliverHarmony(provider, {
          platform: 'harmonyos', env: 'production', bundle: row.bundle, alert_token: row.alert_token,
        }, grant, message, sendAuthorized);
        return status(code === 410 || code === 204 ? finish.immediate(grant, row.revision, code) : code);
      }

      if (!device) return status(404);
      const [, id, grants, grantId] = device;
      const row = db.query<Credential, [string, string]>(
        'SELECT digest, expires FROM devices WHERE id = ? AND bundle = ?',
      ).get(id, provider.bundle);
      if (!row) return status(404);
      if (!timingSafeEqual(row.digest, hash)) return status(401);
      if (row.expires <= now) return status(410);
      if (!grants && req.method === 'PUT') {
        if (!validToken(token)) return status(422);
        db.query('UPDATE devices SET alert_token = ?, revision = revision + 1, expires = ? WHERE id = ?')
          .run(token, expires, id);
      } else if (!grants && req.method === 'DELETE') {
        db.query('DELETE FROM devices WHERE id = ?').run(id);
      } else if (grantId && req.method === 'PUT') {
        const held = target.get(grantId);
        if (!held || held.device !== id) return status(410);
        return status(finish.immediate(grantId, held.revision, 204));
      } else if (grantId && req.method === 'DELETE') {
        db.query('DELETE FROM grants WHERE id = ? AND device = ?').run(grantId, id);
      } else if (grants && !grantId && req.method === 'POST') {
        db.query('DELETE FROM grants WHERE device = ? AND expires <= ?').run(id, now);
        if (db.query('SELECT 1 FROM grants WHERE device = ? LIMIT 1 OFFSET 31').get(id)) return status(409);
        db.query('UPDATE devices SET expires = ? WHERE id = ?').run(expires, id);
        return issue('grant', (grant, hash) => db.query(
          'INSERT INTO grants(id, digest, expires, device) VALUES (?, ?, ?, ?)',
        ).run(grant, hash, expires, id));
      } else {
        return status(404);
      }
      return status(204);
    } catch {
      return status(503);
    } finally {
      active--;
    }
  };
}
