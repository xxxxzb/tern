import { Database } from 'bun:sqlite';
import { closeSync, constants, fstatSync, lstatSync, mkdirSync, openSync, readFileSync } from 'node:fs';
import { isIPv4 } from 'node:net';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { authorizedSender, localHttpsProxy } from './push-auth';
import { createHandler } from './push-server';

const localPort = 18741;
const tailnetPort = 8443;

function tailnetAddress(ip: unknown): ip is string {
  if (typeof ip !== 'string' || !isIPv4(ip)) return false;
  const [first, second] = ip.split('.').map(Number);
  return first === 100 && second >= 64 && second < 128;
}

function privateFile(path: string, flags: number) {
  const fd = openSync(path, flags | constants.O_NOFOLLOW | constants.O_NONBLOCK, 0o600);
  try {
    const file = fstatSync(fd);
    if (!file.isFile() || file.nlink !== 1 || file.uid !== process.getuid!() || (file.mode & 0o7777) !== 0o600) {
      throw new Error('Expected a private file with mode 0600');
    }
    return fd;
  } catch (error) {
    closeSync(fd);
    throw error;
  }
}

function readPrivate(path: string) {
  const fd = privateFile(path, constants.O_RDONLY);
  try {
    return readFileSync(fd, 'utf8');
  } finally {
    closeSync(fd);
  }
}

function readJson(path: string): Record<string, unknown> {
  const text = readPrivate(path);
  try {
    const value = JSON.parse(text);
    if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error();
    return value;
  } catch {
    throw new Error('Invalid Push Kit JSON');
  }
}

export function startGateway(directory: string, defaultPort = localPort) {
  mkdirSync(directory, { recursive: true, mode: 0o700 });
  const dir = lstatSync(directory);
  if (!dir.isDirectory() || dir.uid !== process.getuid!() || (dir.mode & 0o7777) !== 0o700) {
    throw new Error('Expected a private directory with mode 0700');
  }

  const {
    clientId, origin, category = 'WORK', language = 'en', testMessage = false, port, privateTailnet = false, deviceIp,
  } = readJson(join(directory, 'config.json'));
  if (typeof clientId !== 'string' || !/^\d+$/.test(clientId) ||
      typeof origin !== 'string' || !/^https:\/\/[^/?#@\\\s]+\/?$/.test(origin) || !URL.canParse(origin) ||
      typeof category !== 'string' || !category.trim() ||
      (language !== 'en' && language !== 'zh-Hans' && language !== 'zh-Hant') ||
      typeof testMessage !== 'boolean' || typeof privateTailnet !== 'boolean' ||
      (port !== undefined && (typeof port !== 'number' || !Number.isInteger(port) || port < 1 || port > 65535))) {
    throw new Error('Invalid Push Kit configuration');
  }
  const { hostname, host } = new URL(origin);
  if (privateTailnet) {
    if (!tailnetAddress(hostname) || !tailnetAddress(deviceIp) || deviceIp === hostname ||
        origin !== `https://${hostname}:${tailnetPort}` || (port !== undefined && port !== localPort)) {
      throw new Error('Invalid private Push Kit endpoint');
    }
  }
  const tls = privateTailnet ? {
    cert: readPrivate(join(directory, 'server.crt')),
    key: readPrivate(join(directory, 'server.key')),
  } : undefined;
  const account = readJson(join(directory, 'service-account.json'));
  let proxy: string | undefined;
  if (process.platform === 'darwin' && !process.env.HTTPS_PROXY && !process.env.https_proxy) {
    const settings = Bun.spawnSync(['/usr/sbin/scutil', '--proxy']);
    if (settings.success) proxy = localHttpsProxy(settings.stdout.toString());
  }
  const send = authorizedSender(account, proxy);
  const provider: Parameters<typeof createHandler>[1] = {
    projectId: account.project_id as string, clientId, category, language, testMessage, bundle: 'io.github.xxxxzb.tern',
  };
  const path = join(directory, 'push.sqlite');
  closeSync(privateFile(path, constants.O_RDWR | constants.O_CREAT));
  const db = new Database(path, { readwrite: true });
  const servers: Bun.Server<unknown>[] = [];
  async function close() {
    try {
      await Promise.all(servers.map(server => server.stop(true)));
    } finally {
      db.close();
    }
  }
  try {
    const handle = createHandler(db, provider, send);
    const options = {
      development: false, maxRequestBodySize: 8192,
      error: () => new Response(null, { status: 503 }),
    };
    function entry(authority: string, scope: 'proxy' | 'devices' | 'notify') {
      return (req: Request, server: Bun.Server<unknown>) => {
        if (scope === 'devices' && server.requestIP(req)?.address !== deviceIp) {
          return new Response(null, { status: 403 });
        }
        const headers = req.headers;
        if (headers.get('host')?.toLowerCase() !== authority || headers.has('origin') ||
            headers.has('sec-fetch-site') || headers.has('sec-fetch-mode')) {
          return new Response(null, { status: 403 });
        }
        if (scope !== 'proxy') {
          const path = new URL(req.url).pathname;
          const allowed = scope === 'devices' ? /^\/v1\/devices(?:\/|$)/.test(path) :
            req.method === 'POST' && /^\/v1\/grants\/[\w-]{22}\/notify$/.test(path);
          if (!allowed) return new Response(null, { status: 404 });
        }
        return handle(req);
      };
    }
    const local = Bun.serve({
      ...options, hostname: '127.0.0.1', port: privateTailnet ? localPort : port ?? defaultPort,
      fetch: privateTailnet ? entry(`127.0.0.1:${localPort}`, 'notify') : entry(host, 'proxy'),
    });
    servers.push(local);
    if (tls) {
      servers.push(Bun.serve({ ...options, hostname, port: tailnetPort, tls, fetch: entry(host, 'devices') }));
    }
    return { url: local.url, [Symbol.asyncDispose]: close };
  } catch (error) {
    void close();
    throw error;
  }
}

if (import.meta.main) {
  try {
    const gateway = startGateway(join(homedir(), '.ohos', 'tern', 'push'));
    console.log(`Push gateway listening on ${gateway.url}`);
  } catch {
    console.error('Cannot start push gateway. Check ~/.ohos/tern/push, file permissions, configuration and port.');
    process.exitCode = 1;
  }
}
