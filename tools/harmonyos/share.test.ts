import { afterAll, beforeEach, expect, mock, test } from 'bun:test';
import { EventEmitter } from 'node:events';
import { EditRequest } from './project/entry/src/main/ets/editRequest';
import { externalFile } from './project/entry/src/main/ets/share';

const bundle = 'test.receiver';
const image = { utd: 'general.png', uri: 'file://media/Photo/9/截屏%201.png' };
const open = mock(async (_uri: string) => ({ fd: 7 }));
const close = mock(async (_file: { fd: number }) => {});
const receive = mock((_fd: number) => true);
const openUrl = mock((_uri: string) => {});
const clicked = mock((_id: string) => {});
const failure = mock((_message: string) => {});
const networkChanged = mock((_online: boolean) => {});
const net = new EventEmitter();
let netId = 0;
let networkCap: number[] = [];

Bun.plugin({
  name: 'Share Kit receiver',
  setup(build) {
    build.onLoad({ filter: /\/(EntryAbility|notifications|receive)\.ets$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text())
        .replace(/from '(@kit\.[^']+|libentry\.so)'/g, "from 'share-$1'")
        .replace(/from '\.\.\/(receive|notifications)'/g, "from '../$1.ets'")
        .replace(/from '\.\.\/(?:surfaces\/)?(picker|edit|cards|TaskFloat|haptics|keyboard|push)'/g, "from 'mock-$1'")
        .replace(/from '\.\/(liveView|push)'/g, "from 'mock-$1'"),
      loader: 'ts'
    }));
  }
});
mock.module('share-@kit.ArkData', () => ({
  uniformTypeDescriptor: {
    UniformDataType: { IMAGE: 'general.image' },
    getTypeDescriptor: (type: string) => ({ belongsTo: () => type === 'general.png' })
  }
}));
mock.module('share-@kit.ShareKit', () => ({
  systemShare: { getSharedData: async (want: object[] | { records: object[] }) => ({
    getRecords: () => Array.isArray(want) ? want : want.records
  }) }
}));
mock.module('share-@kit.CoreFileKit', () => ({ fileIo: { open, close, OpenMode: { READ_ONLY: 0 } } }));
mock.module('share-@kit.PerformanceAnalysisKit', () => ({ hilog: { warn() {}, info() {} } }));
mock.module('share-libentry.so', () => ({ default: {
  receive, openUrl, clicked, networkChanged, locale() {}, init() {}, stop() {}, foreground() {}, pushEnabled: () => false
} }));
mock.module('share-@kit.AbilityKit', () => ({
  wantAgent: {}, ConfigurationConstant: {},
  AbilityConstant: { LaunchReason: { APP_RECOVERY: 3, CONTINUATION: 4 } },
  UIAbility: class { context = { abilityInfo: { bundleName: bundle }, eventHub: new EventEmitter() }; }
}));
mock.module('share-@kit.LocalizationKit', () => ({
  i18n: { System: { getSystemLanguage: () => 'en', is24HourClock: () => true } }
}));
mock.module('share-@kit.NetworkKit', () => ({
  connection: {
    NetCap: { NET_CAPABILITY_VALIDATED: 16, NET_CAPABILITY_CHECKING_CONNECTIVITY: 31 },
    getDefaultNetSync: () => ({ netId }),
    getNetCapabilitiesSync: () => ({ networkCap }),
    createNetConnection: () => ({ on: net.on.bind(net), register() {}, unregister: () => net.removeAllListeners() })
  }
}));
mock.module('share-@kit.ArkUI', () => ({ window: {} }));
mock.module('share-@kit.ScanKit', () => ({ scanBarcode: {}, scanCore: {} }));
mock.module('share-@kit.BasicServicesKit', () => ({ deviceInfo: {} }));
mock.module('share-@kit.NotificationKit', () => ({ notificationManager: {} }));
mock.module('mock-edit', () => ({ EditMenu: class {} }));
mock.module('mock-picker', () => ({ pick() {} }));
mock.module('mock-haptics', () => ({ haptic() {} }));
mock.module('mock-keyboard', () => ({ KeyboardWindow: class {} }));
mock.module('mock-cards', () => ({ publishCards() {} }));
mock.module('mock-TaskFloat', () => ({ RESTORE_TASK: 'restoreTask', TaskFloat: class { foreground() {} close() {} } }));
mock.module('mock-push', () => ({
  pushClick() {}, refreshPush() {}, registerPush() {}, setGrants() {}, startPush() {}, stopPush() {}
}));
mock.module('mock-liveView', () => ({ liveView() {}, stopLiveView() {} }));
Object.assign(globalThis, { $r: (name: string) => name });

afterAll(() => { Reflect.deleteProperty(globalThis, '$r'); });

const { ShareReceiver } = await import('./project/entry/src/main/ets/receive.ets');
const { default: EntryAbility } = await import('./project/entry/src/main/ets/entryability/EntryAbility.ets');

beforeEach(() => {
  for (const effect of [open, close, receive, failure, openUrl, clicked]) effect.mockClear();
});

test('a local route works before validation and retries once when the same network recovers', () => {
  const ability = new EntryAbility();
  ability.onCreate({}, {});
  netId = 7;
  net.emit('netAvailable');
  expect(networkChanged.mock.calls).toEqual([[true]]);
  networkCap = [16, 31];
  net.emit('netCapabilitiesChange');
  expect(networkChanged).toHaveBeenCalledTimes(1);
  networkCap = [16];
  net.emit('netCapabilitiesChange');
  net.emit('netCapabilitiesChange');
  expect(networkChanged.mock.calls).toEqual([[true], [true]]);
  networkCap = [];
  net.emit('netCapabilitiesChange');
  networkCap = [16];
  ability.onForeground();
  ability.onForeground();
  netId = 9;
  net.emit('netAvailable');
  netId = 0;
  net.emit('netLost');
  expect(networkChanged.mock.calls).toEqual([[true], [true], [true], [true], [false]]);
  ability.onDestroy();
});

test('system recovery cannot replay a QR link, shortcut, notification or image grant', async () => {
  const ability = new EntryAbility();
  const recovery = { launchReason: 3, launchReasonMessage: 'ReasonMessage_Notification' };
  ability.onCreate({ uri: 'tern://pair?expired' }, recovery);
  ability.onNewWant({ parameters: { ternRoute: 'scan' } }, recovery);
  ability.onNewWant({ action: 'notification.open.test', parameters: { notificationId: 'old' } }, recovery);
  ability.onNewWant({ action: 'ohos.want.action.sendData', records: [image] }, recovery);
  await Bun.sleep(0);
  expect(openUrl).not.toHaveBeenCalled();
  expect(clicked).not.toHaveBeenCalled();
  expect(open).not.toHaveBeenCalled();
  ability.onNewWant({ parameters: { ternRoute: 'terminal' } }, {});
  expect(openUrl.mock.calls).toEqual([['tern-internal://terminal']]);
  ability.onDestroy();
});

test('cold and warm image launches do not route a share URI to pairing or notifications', async () => {
  const ability = new EntryAbility();
  const share = { action: 'ohos.want.action.sendData', records: [image], uri: 'tern://pair?ignored' };
  ability.onCreate(share, {});
  await Bun.sleep(0);
  expect(receive).toHaveBeenCalledTimes(1);
  ability.onNewWant(share, {});
  await Bun.sleep(0);
  expect(receive).toHaveBeenCalledTimes(2);
  expect(openUrl).not.toHaveBeenCalled();
  expect(clicked).not.toHaveBeenCalled();
  ability.onNewWant({ uri: 'tern://pair?test' }, {});
  ability.onNewWant({ action: 'notification.open.test', parameters: { notificationId: 'notice' } },
    { launchReasonMessage: 'ReasonMessage_Notification' });
  expect(openUrl).toHaveBeenCalledWith('tern://pair?test');
  expect(clicked).toHaveBeenCalledWith('notice');
  ability.onNewWant(share, { launchReason: 3 });
  ability.onNewWant({ parameters: { ternRoute: 'agent' } }, {});
  expect(openUrl).toHaveBeenLastCalledWith('tern-internal://agent');
  await Bun.sleep(0);
  expect(receive).toHaveBeenCalledTimes(2);
  ability.onDestroy();
});

test('only external file grants can supply image bytes', () => {
  expect(externalFile(image.uri, bundle)).toBe(true);
  expect(externalFile('file://media/Photo/100%25.png', bundle)).toBe(true);
  expect(externalFile('file://com.example.photos/data/storage/el2/base/files/screen.png', bundle)).toBe(true);
  for (const uri of [
    '/data/storage/el2/base/files/a', 'file:///etc/foo', 'file://test.receiver/files/private',
    'file://TEST.RECEIVER/files/x', 'file://media/Photo/../x', 'file://media/Photo/%2e%2e%2fx',
    'file://media/%00.jpg', 'file://media/%ZZ', 'file://other@media/photo', 'file://media/\\a',
    'file://media/Photo/a?x=\0', 'file://media/a#fragment',
    'file://media/%252e%252e%252fx', 'file://media/%255cprivate', 'file://media/%2500',
    'https://example.org/a.png', 'tern://pair?x', 'file://media/' + 'a'.repeat(4096)
  ]) {
    expect(externalFile(uri, bundle)).toBe(false);
  }
});

test('invalid or multiple records never open a file', async () => {
  const receiver = new ShareReceiver();
  for (const records of [[], [image, image], [{ utd: 'general.image' }], [{ ...image, utd: 'general.text' }]]) {
    await receiver.receive(records, bundle, failure);
  }
  expect(open).not.toHaveBeenCalled();
  expect(receive).not.toHaveBeenCalled();
  expect(failure).toHaveBeenCalledTimes(4);
});

test('one grant reaches native once and is closed even when the chooser is busy', async () => {
  const receiver = new ShareReceiver();
  await Promise.all([receiver.receive([image], bundle, failure), receiver.receive([image], bundle, failure)]);
  expect(open).toHaveBeenCalledTimes(1);
  expect(receive).toHaveBeenCalledWith(7);
  expect(close).toHaveBeenCalledTimes(1);
  expect(failure).toHaveBeenCalledTimes(1);
  receive.mockReturnValueOnce(false);
  await receiver.receive([{ ...image, utd: 'general.image' }], bundle, failure);
  expect(close).toHaveBeenCalledTimes(2);
  expect(failure).toHaveBeenCalledTimes(2);
});

test('an ability destroyed while opening a file closes it without delivery', async () => {
  const receiver = new ShareReceiver();
  open.mockImplementationOnce(async () => {
    receiver.stop();
    return { fd: 10 };
  });
  await receiver.receive([image], bundle, failure);
  expect(close).toHaveBeenCalledWith({ fd: 10 });
  expect(receive).not.toHaveBeenCalled();
  expect(failure).not.toHaveBeenCalled();
});

test('open failure does not block the next share', async () => {
  const receiver = new ShareReceiver();
  open.mockRejectedValueOnce(new Error('expired grant'));
  await receiver.receive([image], bundle, failure);
  expect(failure).toHaveBeenCalledTimes(1);
  expect(receive).not.toHaveBeenCalled();
  await receiver.receive([image], bundle, failure);
  expect(receive).toHaveBeenCalledTimes(1);
});

test('only a successful paste click dispatches Paste, and only once', () => {
  const replies: [string, number][] = [];
  const request = (id: string) => new EditRequest([id, 'Paste', 'paste'], (key, i) => replies.push([key, i]));
  const denied = request('1');
  denied.finish(denied.actions[0], false);
  denied.finish(denied.actions[0], true);
  const cancelled = request('2');
  cancelled.finish();
  cancelled.finish(cancelled.actions[0], true);
  const granted = request('3');
  granted.finish(granted.actions[0], true);
  granted.finish();
  expect(replies).toEqual([['1', -1], ['2', -1], ['3', 0]]);
});

test('cut, copy, paste and select all keep the native command indexes', () => {
  const indexes: number[] = [];
  for (const label of ['全选', '剪切', '粘贴', '复制']) {
    const request = new EditRequest(['9', '剪切', 'edit', '复制', 'edit', '粘贴', 'paste', '全选', 'edit'],
      (_id, index) => indexes.push(index));
    request.finish(request.actions.find(a => a.label === label), label === '粘贴');
  }
  expect(indexes).toEqual([3, 0, 2, 1]);
});
