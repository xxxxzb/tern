import { afterEach, expect, mock, spyOn, test } from 'bun:test';
import { constants, generateKeyPairSync, verify } from 'node:crypto';
import { authorizedSender, localHttpsProxy } from './push-auth';

const { publicKey, privateKey } = generateKeyPairSync('rsa', { modulusLength: 2048 });
const account = {
  project_id: '1234567890123456789', key_id: 'test-key', sub_account: 'test-issuer',
  private_key: privateKey.export({ format: 'pem', type: 'pkcs8' }).toString(),
  token_uri: 'https://example.invalid/',
};
const host = 'https://push-api.cloud.huawei.com';
const send = host + '/v3/1234567890123456789/messages:send';
const revoke = host + '/v1/987/messages:revoke';
const headers = { 'Content-Type': 'application/json', 'push-type': '0' };

afterEach(() => mock.restore());

test('only follows an enabled loopback HTTPS proxy for the Huawei request', async () => {
  const settings = '  HTTPSEnable : 1\n  HTTPSPort : 8001\n  HTTPSProxy : 127.0.0.1\n';
  const http = spyOn(globalThis, 'fetch').mockResolvedValue(new Response());
  await authorizedSender(account, localHttpsProxy(settings))(send, headers, '{}');
  expect(http.mock.calls[0][1]).toHaveProperty('proxy', 'http://127.0.0.1:8001');
  for (const invalid of [
    settings.replace('Enable : 1', 'Enable : 0'), settings.replace('8001', '65536'),
    settings.replace('127.0.0.1', '127.0.0.1.example.com'), settings.replaceAll('HTTPS', 'HTTP'),
  ]) expect(localHttpsProxy(invalid)).toBeUndefined();
});

test('sends the signed Push Kit JWT only to the project send and client revoke endpoints', async () => {
  const http = spyOn(globalThis, 'fetch').mockResolvedValue(new Response(null, { status: 429 }));
  const post = authorizedSender({ ...account, private_key: account.private_key.replace(/\n/g, '\\n') });
  const before = Math.floor(Date.now() / 1000);
  for (const url of [send, revoke]) {
    const response = await post(url, { ...headers, authorization: 'other', Host: 'example.invalid' }, '{}');
    expect(response.status).toBe(429);
    const [target, init] = http.mock.calls.at(-1)!;
    expect(target).toBe(url);
    expect(init).toMatchObject({ method: 'POST', body: '{}', redirect: 'error' });
    expect(init?.signal).toBeInstanceOf(AbortSignal);
    const sent = new Headers(init?.headers);
    expect(sent.has('host')).toBeFalse();
    expect(sent.get('content-type')).toBe('application/json');
    expect(sent.get('push-type')).toBe('0');
    const auth = sent.get('authorization')!;
    expect(/^Bearer [\w-]+\.[\w-]+\.[\w-]+$/.test(auth)).toBeTrue();
    const [header, payload, signature] = auth.slice(7).split('.');
    expect(JSON.parse(Buffer.from(header, 'base64url').toString())).toEqual({
      alg: 'PS256', typ: 'JWT', kid: 'test-key',
    });
    const claims = JSON.parse(Buffer.from(payload, 'base64url').toString());
    expect(claims.iat).toBeGreaterThanOrEqual(before);
    expect(claims.iat).toBeLessThanOrEqual(Math.floor(Date.now() / 1000));
    expect(claims).toEqual({
      iss: 'test-issuer', aud: 'https://oauth-login.cloud.huawei.com/oauth2/v3/token',
      iat: claims.iat, exp: claims.iat + 3600,
    });
    expect(verify('sha256', Buffer.from(header + '.' + payload), {
      key: publicKey, padding: constants.RSA_PKCS1_PSS_PADDING, saltLength: 32,
    }, Buffer.from(signature, 'base64url'))).toBeTrue();
  }
  expect(http).toHaveBeenCalledTimes(2);
});

test('rejects other hosts, projects, paths and URL suffixes before fetching', async () => {
  const http = spyOn(globalThis, 'fetch').mockResolvedValue(new Response());
  const post = authorizedSender(account);
  for (const url of [
    send.replace('https:', 'http:'), send.replace(host, host + '@example.invalid'),
    send.replace(host, host + '.example.invalid'), host + '/v3/999/messages:send',
    send + '?x', revoke + '#x', revoke.replace('987', '../987'), revoke.replace('v1', 'v3'),
  ]) {
    await expect(post(url, headers, '{}')).rejects.toThrow();
  }
  expect(http).not.toHaveBeenCalled();
});

test('rejects incomplete accounts and invalid or non-RSA private keys without echoing them', () => {
  const ec = generateKeyPairSync('ec', { namedCurve: 'prime256v1' }).privateKey;
  for (const key of [
    null, {}, { ...account, key_id: ' ' }, { ...account, sub_account: 123 },
    { ...account, project_id: '../123' }, { ...account, private_key: 'secret-value' },
    { ...account, private_key: ec.export({ type: 'pkcs8', format: 'pem' }) },
  ]) {
    expect(() => authorizedSender(key)).toThrow(/^(?!.*(?:secret-value|PRIVATE KEY)).+$/);
  }
});

test('drops transport errors containing request secrets', async () => {
  spyOn(globalThis, 'fetch').mockRejectedValue(new Error('secret-value'));
  await expect(authorizedSender(account)(send, headers, '{}')).rejects.toThrow(/^(?!.*secret-value).+$/);
});
