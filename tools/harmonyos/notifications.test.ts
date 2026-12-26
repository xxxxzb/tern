import { expect, mock, test } from 'bun:test';
import { resolve } from 'node:path';
import { deliverHarmony } from './push-gateway';
import { isPushRoute, pushId } from './project/entry/src/main/ets/pushRoute';

const ets = resolve(import.meta.dir, 'project/entry/src/main/ets');
Bun.plugin({
  name: 'notifications-arkts',
  setup(build) {
    build.onLoad({ filter: /\/(notifications|liveView|push)\.ets$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text()).replace(/from '\.\/(liveView|push)'/g, "from './$1.ets'"),
      loader: 'ts',
    }));
  },
});

const grant = 'AAAAAAAAAAAAAAAAAAAAAA';
const route = grant + '.pane-42';
const launch = { launchReasonMessage: 'ReasonMessage_Notification' };
const context = {
  abilityInfo: { bundleName: 'org.example.phone', name: 'EntryAbility', moduleName: 'entry' },
  applicationInfo: { labelId: 1 },
  resourceManager: { getStringSync: () => 'Tern', getStringByNameSync: (name: string) => name },
};
const device = { platform: 'harmonyos', bundle: context.abilityInfo.bundleName, env: 'production', alert_token: 'test' };
const provider = { bundle: device.bundle, projectId: '123', clientId: '456', category: 'TEST' };
const notice = { id: route, kind: 'needs-you' as const, ttl_s: 1800, sealed: 'sensitive' };
let enabled = false;
let permission = true;
let receive: (message: { data: string }) => void;
let rotate: (token: string) => void;
let getToken = async () => 'initial';
const tokens: (string | undefined)[] = [];
const alerts = new Map<string, any>();
const removed: number[] = [];
const views = new Map<number, any>();
const transitions: string[] = [];
Object.assign(globalThis, { canIUse: () => true });
mock.module('libentry.so', () => ({ default: {
  pushEnabled: () => enabled, pushToken: (token?: string) => tokens.push(token),
} }));
mock.module('@kit.PushKit', () => ({ pushService: {
  receiveMessage: (_: string, __: unknown, cb: typeof receive) => { receive = cb; },
  on: (_: string, __: unknown, cb: typeof rotate) => { rotate = cb; },
  off: () => {}, getToken: () => getToken(),
} }));
mock.module('@kit.AbilityKit', () => ({ wantAgent: {
  OperationType: { START_ABILITY: 1 }, WantAgentFlags: { CONSTANT_FLAG: 1 },
  getWantAgent: async (options: any) => options.wants[0],
} }));
mock.module('@kit.PerformanceAnalysisKit', () => ({ hilog: { warn: () => {}, error: () => {} } }));
mock.module('@kit.BasicServicesKit', () => ({ deviceInfo: { sdkApiVersion: 26 } }));
mock.module('@kit.NotificationKit', () => ({ notificationManager: {
  isNotificationEnabled: async () => permission,
  SlotType: { SERVICE_INFORMATION: 'service', CONTENT_INFORMATION: 'content' },
  ContentType: { NOTIFICATION_CONTENT_BASIC_TEXT: 1 },
  publish: async (n: any) => alerts.set(n.label, n),
  cancel: async (id: number, label?: string) => label ? alerts.delete(label) : removed.push(id),
} }));
mock.module('@kit.LiveViewKit', () => ({ liveViewManager: {
  LifeCycleMode: { AUTO_STOP_WHEN_APP_TERMINATE: 1 },
  isLiveViewEnabled: async () => permission,
  getActiveLiveView: async (id: number) => {
    if (!views.has(id)) throw { code: 1003500009 };
    return views.get(id);
  },
  startLiveView: async (view: any) => {
    transitions.push('start');
    views.set(view.id, view);
    return { resultCode: 0 };
  },
  updateLiveView: async (view: any) => {
    transitions.push('update');
    views.set(view.id, view);
    return { resultCode: 0 };
  },
  stopLiveView: async (view: any) => {
    transitions.push('stop');
    views.delete(view.id);
    return { resultCode: 0 };
  },
} }));
const api = await import(ets + '/notifications.ets');
const settle = () => new Promise<void>(resolve => setImmediate(resolve));
const run = (op: string, args: string[]) => api.notification(context, op, args);

test('session groups keep independent tap routes, mute turns and remove the resolved request', async () => {
  run('notify', ['1234567812345678', 'pane:1', 'approval', '', 'private', '0', 'shared']);
  run('notify', ['1234567812345679', 'pane:2', 'done', '', '', '1', 'shared']);
  await settle();
  const [urgent, done] = [...alerts.values()];
  expect(urgent.groupName).toBe('shared');
  expect(done.groupName).toBe(urgent.groupName);
  expect(urgent.notificationSlotType).toBe('service');
  expect(urgent.notificationFlags).toEqual({ lockScreenEnabled: 2 });
  expect(done.notificationFlags).toEqual({ lockScreenEnabled: 2, vibrationEnabled: 2, soundEnabled: 2, bannerEnabled: 2 });
  expect(api.notificationClick(urgent.wantAgent, launch)).toBe('pane:1');
  expect(api.notificationClick(done.wantAgent, launch)).toBe('pane:2');
  expect(api.notificationClick(done.wantAgent, {})).toBeUndefined();
  run('notifyRemove', [urgent.label, 'pane:1']);
  await settle();
  expect([...alerts.keys()]).toEqual([done.label]);
});

test('local live view checks permission, follows a new task and ends even with a pending update', async () => {
  const label = '0123456789abcdef';
  const first = 'pane:ohos:{"host":18446744073709551615,"window":2,"space":3,"key":4,"tab":5,"pane":1}';
  const second = first.replace('"pane":1', '"pane":2');
  const show = (state: string, target: string) =>
    run('notifyLive', [label, 'PROGRESS', JSON.stringify({ state, target, title: 'private' }), '180', '0']);
  show('working', 'pane:1');
  await settle();
  expect(views.size).toBe(0);
  permission = false;
  show('working', first);
  await settle();
  expect(views.size).toBe(0);
  permission = true;
  show('working', first);
  show('waiting', second);
  await settle();
  const [view] = views.values();
  expect(view.isMute).toBe(true);
  expect(JSON.stringify(view)).not.toContain('private');
  expect(view.liveViewData.primary.aliveTime).toBe(180);
  expect(api.notificationClick(view.liveViewData.primary.clickAction, launch)).toBe(second);
  show('working', first);
  run('notifyEnd', [label, '', '0']);
  await settle();
  expect(views.size).toBe(0);
  expect(transitions).toEqual(['start', 'update', 'update', 'stop']);
});

test('Push Kit stays off by default, rejects denied registration and ignores late tokens after rotation or teardown', async () => {
  api.startNotifications({ context });
  expect(receive).toBeUndefined();
  expect(api.notificationClick({ parameters: { ternPushId: route } }, launch)).toBeUndefined();
  enabled = true;
  api.startNotifications({ context });
  permission = false;
  run('notifyRegister', []);
  await settle();
  expect(tokens).toEqual([undefined]);
  permission = true;
  run('notifyRegister', []);
  await settle();
  expect(tokens.at(-1)).toBe('initial');
  const pending = Promise.withResolvers<string>();
  getToken = () => pending.promise;
  run('notifyRegister', []);
  await settle();
  rotate('new');
  pending.resolve('stale');
  await settle();
  api.stopNotifications();
  rotate('after teardown');
  await settle();
  expect(tokens).toEqual([undefined, 'initial', 'new']);
});

test('gateway routes anonymous alerts, foreground receives without clicking, and clear revokes the same id', async () => {
  enabled = true;
  api.startNotifications({ context });
  const requests: any[] = [];
  const send = async (url: string, headers: Record<string, string>, body: string) => {
    requests.push({ url, headers, body: JSON.parse(body) });
    return Response.json({ code: '80000000' });
  };
  for (const kind of ['needs-you', 'finished', 'failed', 'clear'] as const) {
    expect(await deliverHarmony(provider, device, grant, { ...notice, kind }, send)).toBe(204);
  }
  const [urgent, done, failed, clear] = requests;
  expect(urgent.url).toEndWith('/v3/123/messages:send');
  expect(JSON.stringify(requests)).not.toContain(notice.sealed);
  const alert = urgent.body.payload.notification;
  expect(alert.foregroundShow).toBe(false);
  expect(alert.notificationFlags.isSoundEnabled).toBe(true);
  expect(done.body.payload.notification.notificationFlags.isSoundEnabled).toBe(false);
  expect(failed.body.payload.notification.notificationFlags.isVibrationEnabled).toBe(false);
  const want = { parameters: alert.clickAction.data };
  expect(api.notificationClick(want, launch)).toBe(route);
  expect(api.notificationClick(want, {})).toBeUndefined();
  expect(api.notificationClick({ parameters: { ternPushId: 'plugin:secret:action' } }, launch)).toBeUndefined();
  receive({ data: JSON.stringify(urgent.body.payload) });
  expect(removed).toEqual([]);
  run('notifyGrants', [grant]);
  receive({ data: JSON.stringify(urgent.body.payload) });
  run('notifyRemove', ['1234567890abcdef', route]);
  await settle();
  expect(removed).toEqual([alert.notifyId, alert.notifyId]);
  expect(clear.url).toEndWith('/v1/456/messages:revoke');
  expect(clear.body).toEqual({ notifyId: alert.notifyId, token: [device.alert_token] });
  api.stopNotifications();
});

test('invalid routes, unrelated grants and other bundles never reach the provider', async () => {
  let calls = 0;
  const send = async () => { calls++; return Response.json({ code: '80300007' }); };
  for (const id of ['pane:1', route + '\n', grant + '.pane-72057594037927936', grant + '.pane-0']) {
    expect(isPushRoute(id)).toBe(false);
    expect(await deliverHarmony(provider, device, grant, { ...notice, id }, send)).toBe(400);
  }
  expect(await deliverHarmony(provider, device, 'other', notice, send)).toBe(400);
  expect(await deliverHarmony(provider, { ...device, bundle: 'other' }, grant, notice, send)).toBe(422);
  expect(calls).toBe(0);
  expect(await deliverHarmony(provider, device, grant, notice, send)).toBe(410);
  expect(calls).toBe(1);
  expect(pushId(route)).not.toBe(pushId(grant + '.pane-43'));
});
