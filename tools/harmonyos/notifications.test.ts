import { beforeEach, expect, mock, test } from 'bun:test';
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
let focused = true;
let showing = true;
const context = {
  windowStage: { getMainWindowSync: () => ({ isFocused: () => focused, isWindowShowing: () => showing }) },
  abilityInfo: { bundleName: 'org.example.phone', name: 'EntryAbility', moduleName: 'entry' },
  applicationInfo: { labelId: 1 },
  resourceManager: { getStringSync: () => 'Tern', getStringByNameSync: (name: string) => name },
};
const device = { platform: 'harmonyos', bundle: context.abilityInfo.bundleName, env: 'production', alert_token: 'test' };
const provider = { bundle: device.bundle, projectId: '123', clientId: '456', category: 'TEST' };
const notice = { id: route, kind: 'needs-you' as const, ttl_s: 1800, sealed: 'sensitive' };
let enabled = false;
let permission = true;
let permissionRequests = 0;
let agentReady: Promise<void> | undefined;
const published: string[] = [];
let receive: ((message: { data: string }) => void) | undefined;
let startError: number | undefined;
let rotate: (token: string) => void;
let getToken = async () => 'initial';
const registrations: [string | undefined, number][] = [];
const alerts = new Map<string, any>();
const removed: number[] = [];
const views = new Map<number, any>();
const transitions: string[] = [];
let liveResult = 0;
let liveDenied = false;
Object.assign(globalThis, { canIUse: () => true });
mock.module('libentry.so', () => ({ default: {
  pushEnabled: () => enabled,
  pushToken: (token: string | undefined, status: number) => registrations.push([token, status]),
} }));
mock.module('@kit.PushKit', () => ({ pushService: {
  receiveMessage: (_: string, __: unknown, cb: typeof receive) => {
    if (startError) throw { code: startError };
    receive = cb;
  },
  on: (_: string, __: unknown, cb: typeof rotate) => { rotate = cb; },
  off: () => {}, getToken: () => getToken(),
} }));
mock.module('@kit.AbilityKit', () => ({ wantAgent: {
  OperationType: { START_ABILITY: 1 }, WantAgentFlags: { CONSTANT_FLAG: 1 },
  getWantAgent: async (options: any) => {
    await agentReady;
    return options.wants[0];
  },
} }));
mock.module('@kit.PerformanceAnalysisKit', () => ({ hilog: { warn: () => {}, error: () => {} } }));
mock.module('@kit.BasicServicesKit', () => ({ deviceInfo: { sdkApiVersion: 26 } }));
mock.module('@kit.NotificationKit', () => ({ notificationManager: {
  isNotificationEnabled: async () => permission,
  requestEnableNotification: async () => {
    permissionRequests++;
    throw new Error('denied');
  },
  SlotType: { SERVICE_INFORMATION: 'service', CONTENT_INFORMATION: 'content' },
  ContentType: { NOTIFICATION_CONTENT_BASIC_TEXT: 1 },
  publish: async (n: any) => {
    published.push(n.label);
    alerts.set(n.label, n);
  },
  cancel: async (id: number, label?: string) => label ? alerts.delete(label) : removed.push(id),
} }));
mock.module('@kit.LiveViewKit', () => ({ liveViewManager: {
  LifeCycleMode: { AUTO_STOP_WHEN_APP_TERMINATE: 1 },
  LayoutType: { LAYOUT_TYPE_DEFAULT: -1 },
  isLiveViewEnabled: async () => permission,
  getActiveLiveView: async (id: number) => {
    if (!views.has(id)) throw { code: 1003500009 };
    return views.get(id);
  },
  startLiveView: async (view: any) => {
    transitions.push('start');
    if (liveDenied) throw { code: 1003500005 };
    views.set(view.id, view);
    return { resultCode: liveResult };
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

beforeEach(() => {
  focused = showing = true;
  liveResult = 0;
  liveDenied = false;
  views.clear();
  transitions.length = 0;
  agentReady = undefined;
  enabled = false;
  permission = true;
  permissionRequests = 0;
  receive = undefined;
  startError = undefined;
  alerts.clear();
  getToken = async () => 'initial';
  registrations.length = 0;
  published.length = 0;
});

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

test('denial skips local delivery but still allows removal and later delivery without another prompt', async () => {
  const old = 'ab00000000000001';
  const next = 'ab00000000000002';
  run('notify', [old, 'pane:1', 'approval', '', '', '0', 'session']);
  await settle();
  expect(alerts.has(old)).toBe(true);
  permission = false;
  run('notifyPermission', []);
  run('notify', [next, 'pane:2', 'approval', '', '', '0', 'session']);
  run('notifyRemove', [old, 'pane:1']);
  await settle();
  expect(alerts.size).toBe(0);
  permission = true;
  run('notify', [next, 'pane:2', 'done', '', '', '1', 'session']);
  await settle();
  expect(alerts.get(next).notificationFlags.soundEnabled).toBe(2);
  expect(permissionRequests).toBe(1);
});

test('a Mac resolution or replacement during WantAgent creation never sounds the obsolete request', async () => {
  const first = 'cd00000000000001';
  const second = 'cd00000000000002';
  const deferred = Promise.withResolvers<void>();
  agentReady = deferred.promise;
  run('notify', [first, 'pane:1', 'approval', '', '', '0', 'session']);
  run('notify', [second, 'pane:2', 'approval', '', '', '0', 'session']);
  await settle();
  run('notifyRemove', [first, 'pane:1']);
  run('notify', [second, 'pane:2', 'done', '', '', '1', 'session']);
  deferred.resolve();
  agentReady = undefined;
  await settle();
  expect(published).toEqual([second]);
  expect(alerts.get(second).notificationFlags.soundEnabled).toBe(2);
});

test('a local notification retains the exact cold-start route without a push service', async () => {
  const label = 'ef00000000000001';
  const target = 'pane:ohos:{"host":18446744073709551615,"window":2,"space":3,"key":4,"tab":5,"pane":42}';
  api.startNotifications({ context });
  run('notify', [label, target, 'approval', '', '', '0', 'session']);
  await settle();
  const want = alerts.get(label).wantAgent;
  api.stopNotifications();
  api.startNotifications({ context });
  expect(api.notificationClick(want, launch)).toBe(target);
  expect(api.notificationClick(want, {})).toBeUndefined();
  expect(registrations).toEqual([]);
  api.stopNotifications();
});

const liveLabel = '0123456789abcdef';
const liveTarget = 'pane:ohos:{"host":18446744073709551615,"window":2,"space":3,"key":4,"tab":5,"pane":1}';
const show = (create: boolean, state = 'working', target = liveTarget, event = 'PROGRESS') =>
  run('notifyLive', [liveLabel, event, JSON.stringify({ create, state, target, title: 'private' }), '180', '0']);
const end = () => run('notifyEnd', [liveLabel, '', '0']);

test('local live view requires PROGRESS, permission, a foreground window and an explicit start', async () => {
  show(true, 'working', 'pane:1');
  show(true, 'working', liveTarget, 'TEST');
  show(true, 'done');
  show(false);
  run('notifyLive', [liveLabel, 'PROGRESS', JSON.stringify({ state: 'working', target: liveTarget }), '180', '0']);
  await settle();
  permission = false;
  show(true);
  await settle();
  permission = true;
  showing = false;
  show(true);
  await settle();
  showing = true;
  const deferred = Promise.withResolvers<void>();
  agentReady = deferred.promise;
  show(true);
  await settle();
  focused = false;
  deferred.resolve();
  await settle();
  expect(transitions).toEqual([]);
});

test('local live view uses a private basic layout, follows only its task in background and ends immediately', async () => {
  show(true);
  await settle();
  const [view] = views.values();
  expect(view.isMute).toBe(true);
  expect(JSON.stringify(view)).not.toContain('private');
  const primary = view.liveViewData.primary;
  expect(primary.title).toBe('Tern');
  expect(primary.content).toEqual([{ text: 'live_working' }]);
  expect(primary.layoutData).toEqual({ layoutType: -1 });
  expect(primary.aliveTime).toBe(180);
  expect(primary.keepTime).toBe(0);
  expect(api.notificationClick(primary.clickAction, launch)).toBe(liveTarget);
  focused = showing = false;
  show(false, 'waiting', liveTarget.replace('"pane":1', '"pane":2'));
  show(false, 'waiting');
  await settle();
  expect(views.get(view.id).liveViewData.primary.content).toEqual([{ text: 'live_waiting' }]);
  show(false);
  end();
  await settle();
  expect(views.size).toBe(0);
  expect(transitions).toEqual(['start', 'update', 'stop']);
});

test('local live view never restarts a rejected or dismissed task on updates', async () => {
  liveDenied = true;
  show(true);
  show(false, 'waiting');
  await settle();
  end();
  await settle();
  expect(transitions).toEqual(['start']);
  liveDenied = false;
  show(true);
  await settle();
  views.clear();
  show(false, 'waiting');
  show(false);
  await settle();
  expect(views.size).toBe(0);
  expect(transitions).toEqual(['start', 'start']);
});

test('local live view removes a partially created layout and ignores later updates', async () => {
  liveResult = 3;
  show(true);
  show(false, 'waiting');
  await settle();
  expect(views.size).toBe(0);
  expect(transitions).toEqual(['start', 'stop']);
});

test('local live view cancels a pending start on end or ability teardown', async () => {
  for (const cancel of [end, api.stopNotifications]) {
    const deferred = Promise.withResolvers<void>();
    agentReady = deferred.promise;
    show(true);
    await settle();
    cancel();
    deferred.resolve();
    await settle();
    expect(transitions).toEqual([]);
  }
});

test('Push Kit stays off by default, rejects denied registration and ignores late tokens after rotation or teardown', async () => {
  api.startNotifications({ context });
  expect(receive).toBeUndefined();
  expect(api.notificationClick({ parameters: { ternPushId: route } }, launch)).toBeUndefined();
  run('notifyRegister', []);
  await settle();
  expect(registrations).toEqual([[undefined, -1]]);
  enabled = true;
  api.startNotifications({ context });
  permission = false;
  run('notifyRegister', []);
  await settle();
  expect(registrations.at(-1)).toEqual([undefined, -2]);
  permission = true;
  run('notifyRegister', []);
  await settle();
  expect(registrations.at(-1)).toEqual(['initial', 0]);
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
  expect(registrations).toEqual([[undefined, -1], [undefined, -2], ['initial', 0], ['new', 0]]);
});

test('a Push Kit startup error survives until registration and clears on restart', async () => {
  enabled = true;
  startError = 1000900012;
  api.startNotifications({ context });
  const want = { parameters: { ternPushId: route } };
  expect(api.notificationClick(want, {})).toBeUndefined();
  expect(api.notificationClick({ parameters: { ternPushId: 'invalid' } }, launch)).toBeUndefined();
  expect(api.notificationClick(want, launch)).toBe(route);
  run('notifyRegister', []);
  await settle();
  api.stopNotifications();
  expect(api.notificationClick(want, launch)).toBeUndefined();
  startError = undefined;
  api.startNotifications({ context });
  run('notifyRegister', []);
  await settle();
  api.stopNotifications();
  expect(registrations).toEqual([[undefined, 1000900012], ['initial', 0]]);
});

test('registration forwards only numeric Push Kit errors and distinguishes an empty result', async () => {
  enabled = true;
  api.startNotifications({ context });
  getToken = async () => { throw { code: 1000900010, message: 'private details' }; };
  run('notifyRegister', []);
  await settle();
  expect(registrations).toEqual([[undefined, 1000900010]]);
  for (const code of ['private details', -1, 1.5, 0xFFFFFFFF, undefined]) {
    registrations.length = 0;
    getToken = async () => { throw { code }; };
    run('notifyRegister', []);
    await settle();
    expect(registrations).toEqual([[undefined, -3]]);
  }
  getToken = async () => '';
  run('notifyRegister', []);
  await settle();
  api.stopNotifications();
  expect(registrations.at(-1)).toEqual(['', 0]);
});

test('denying the notification prompt supersedes a pending registration', async () => {
  enabled = true;
  api.startNotifications({ context });
  const pending = Promise.withResolvers<string>();
  getToken = () => pending.promise;
  run('notifyRegister', []);
  await settle();
  permission = false;
  run('notifyPermission', []);
  await settle();
  pending.resolve('stale');
  await settle();
  api.stopNotifications();
  expect(registrations).toEqual([[undefined, -2]]);
});

test('a late registration error cannot replace a rotated token or outlive the ability', async () => {
  enabled = true;
  api.startNotifications({ context });
  for (const finish of [() => rotate('new'), () => api.stopNotifications()]) {
    const pending = Promise.withResolvers<string>();
    getToken = () => pending.promise;
    run('notifyRegister', []);
    await settle();
    finish();
    pending.reject({ code: 1000900010 });
    await settle();
  }
  expect(registrations).toEqual([['new', 0]]);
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
  expect(urgent.body.pushOptions.testMessage).toBeUndefined();
  expect(await deliverHarmony({ ...provider, testMessage: true }, device, grant, notice, send)).toBe(204);
  expect(requests[4].body.pushOptions.testMessage).toBe(true);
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
  receive!({ data: JSON.stringify(urgent.body.payload) });
  expect(removed).toEqual([]);
  run('notifyGrants', [grant]);
  receive!({ data: JSON.stringify(urgent.body.payload) });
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
