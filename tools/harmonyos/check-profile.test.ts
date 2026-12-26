import { expect, test } from 'bun:test';
import { checkProfile } from './check-profile';

const window = { name: 'ohos.permission.FLOAT_VIEW' };
const ball = { name: 'ohos.permission.USE_FLOAT_BALL' };
const profile = {
  'bundle-info': { 'bundle-name': 'io.github.xxxxzb.tern', 'app-identifier': '123' },
  validity: { 'not-before': 10, 'not-after': 20 },
  acls: { 'allowed-acls': [window.name, ball.name] },
};

test('a floating debug profile alone cannot activate a Push Kit build', () => {
  checkProfile(profile, [window, ball], false, 10);
  expect(() => checkProfile(profile, [window, ball], true, 10)).toThrow('Push Kit');
  const linked = { ...profile, 'app-services-capabilities': { 'com.huawei.service.push.base_service': {} } };
  checkProfile(linked, [window, ball], true, 10);
  expect(() => checkProfile({ ...linked, acls: { 'allowed-acls': [window.name] } }, [window, ball], true, 10))
    .toThrow(ball.name);
  expect(() => checkProfile({ ...linked, acls: undefined }, [window], true, 10)).toThrow(window.name);
  expect(() => checkProfile(linked, [window], true, 20)).toThrow('validity');
  expect(() => checkProfile(linked, [window], true, 9)).toThrow('validity');
});
