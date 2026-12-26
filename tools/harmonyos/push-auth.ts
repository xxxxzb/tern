import { constants, createPrivateKey, sign, type KeyObject } from 'node:crypto';
import type { deliverHarmony } from './push-gateway';

const aud = 'https://oauth-login.cloud.huawei.com/oauth2/v3/token';
const revoke = /^https:\/\/push-api\.cloud\.huawei\.com\/v1\/\d+\/messages:revoke$/;

function encode(value: object): string {
  return Buffer.from(JSON.stringify(value)).toString('base64url');
}

export function localHttpsProxy(settings: string): string | undefined {
  if (!/^\s*HTTPSEnable : 1\s*$/m.test(settings) ||
      !/^\s*HTTPSProxy : 127\.0\.0\.1\s*$/m.test(settings)) return;
  const port = Number(/^\s*HTTPSPort : (\d+)\s*$/m.exec(settings)?.[1]);
  if (port >= 1 && port <= 65535) return `http://127.0.0.1:${port}`;
}

export function authorizedSender(key: unknown, proxy?: string): Parameters<typeof deliverHarmony>[4] {
  if (!key || typeof key !== 'object') throw new Error('Invalid Push Kit service account');
  const { project_id, key_id: kid, sub_account: iss, private_key } = key as Record<string, unknown>;
  if (typeof project_id !== 'string' || !/^\d+$/.test(project_id) ||
      typeof kid !== 'string' || !kid.trim() || typeof iss !== 'string' || !iss.trim() ||
      typeof private_key !== 'string') {
    throw new Error('Invalid Push Kit service account');
  }
  let rsa: KeyObject;
  try {
    rsa = createPrivateKey(private_key.replace(/\\n/g, '\n'));
  } catch {
    throw new Error('Invalid Push Kit private key');
  }
  if (rsa.asymmetricKeyType !== 'rsa') throw new Error('Push Kit requires an RSA private key');

  const header = encode({ kid, typ: 'JWT', alg: 'PS256' });
  const send = `https://push-api.cloud.huawei.com/v3/${project_id}/messages:send`;
  return async (url, headers, body) => {
    if (typeof url !== 'string' || (url !== send && !revoke.test(url))) {
      throw new Error('Invalid Push Kit endpoint');
    }
    try {
      const iat = Math.floor(Date.now() / 1000);
      const input = header + '.' + encode({ iss, aud, iat, exp: iat + 3600 });
      const signature = sign('sha256', Buffer.from(input), {
        key: rsa, padding: constants.RSA_PKCS1_PSS_PADDING, saltLength: 32,
      });
      return await fetch(url, {
        method: 'POST', body, proxy, redirect: 'error', signal: AbortSignal.timeout(10_000),
        headers: {
          'Content-Type': headers['Content-Type'] ?? 'application/json',
          'push-type': headers['push-type'] ?? '0',
          Authorization: 'Bearer ' + input + '.' + signature.toString('base64url'),
        },
      });
    } catch {
      throw new Error('Push Kit request failed');
    }
  };
}
