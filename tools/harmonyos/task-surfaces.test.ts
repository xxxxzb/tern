import { expect, mock, test } from 'bun:test';
import { CardStatus, TaskStatus } from './project/entry/src/main/ets/surfaces/status';

Bun.plugin({
  name: 'Task surfaces',
  setup(build) {
    build.onLoad({ filter: /\/surfaces\/(cards|TaskFormAbility|TaskFloat)\.ets$/ }, async ({ path }) => ({
      contents: (await Bun.file(path).text())
        .replace(/from '(@kit\.[^']+)'/g, "from 'tasks-$1'")
        .replace("from './cards'", "from './cards.ets'")
        .replaceAll('canIUse(', 'supported(')
        .replaceAll('$r(', 'resource(')
        .replace('new LocalStorage()', 'new TaskStorage()')
        .concat('\nfunction supported() { return true; } function resource(id) { return { id }; } class TaskStorage { setOrCreate() {} }'),
      loader: 'ts'
    }));
  }
});

const stored = new Map<string, unknown>();
const permission = mock(async () => ({ authResults: [-1] }));
const start = mock(async () => {});
const bind = mock(async (_view: object, _ball: object, _params: object) => {});
const unbind = mock(async () => {});
const updateBall = mock(async (_params: object) => {});
let mayBind = false;
let changed: (info: { state: number }) => void;
mock.module('tasks-@kit.ArkData', () => ({ preferences: {
  StorageType: { GSKV: 1 },
  getPreferencesSync: () => ({
    putSync: (key: string, value: unknown) => stored.set(key, value),
    deleteSync: (key: string) => stored.delete(key),
    getSync: (key: string) => stored.get(key),
    getAllSync: () => Object.fromEntries(stored)
  })
} }));
const updateForm = mock(async (_id: string, _data: object) => {});
mock.module('tasks-@kit.FormKit', () => ({
  FormExtensionAbility: class { context = {}; },
  formInfo: { FormParam: { IDENTITY_KEY: 'identity' } },
  formBindingData: { createFormBindingData: (data: object) => data },
  formProvider: { updateForm }
}));
mock.module('tasks-@kit.PerformanceAnalysisKit', () => ({ hilog: { warn() {} } }));
mock.module('tasks-@kit.ArkUI', () => ({ floatingBall: {
  isFloatingBallEnabled: () => true,
  FloatingBallTemplate: { NORMAL: 2 },
  create: async () => ({ updateFloatingBall: updateBall })
}, floatView: {
  isFloatViewEnabled: () => true,
  FloatViewTemplateType: { ROUNDED_RECTANGLE: 1 },
  FloatViewState: { STARTED: 1, STOPPED: 3, IN_FLOATING_BALL: 5, ERROR: 6 },
  bind, unbind,
  create: async () => ({
    onStateChange(callback: typeof changed) { changed = callback; }, offStateChange() {},
    setUIContext: async () => {}, start, stop: async () => changed({ state: 3 })
  })
} }));
mock.module('tasks-@kit.AbilityKit', () => ({ abilityAccessCtrl: {
  GrantStatus: { PERMISSION_GRANTED: 0 },
  createAtManager: () => ({ checkAccessTokenSync: () => mayBind ? 0 : -1, requestPermissionsFromUser: permission })
} }));

const { publishCards } = await import('./project/entry/src/main/ets/surfaces/cards.ets');
const { default: Form } = await import('./project/entry/src/main/ets/surfaces/TaskFormAbility.ets');
const { TaskFloat } = await import('./project/entry/src/main/ets/surfaces/TaskFloat.ets');

test('scheduled refresh and new cards clear stale or future counts without republishing the snapshot', () => {
  const form = new Form();
  const id = '123';
  const want = { parameters: { identity: id } };
  const unknown = { connection: 'unknown', attention: '', running: '', finished: '', updated: '' };
  for (const at of [Date.now() - 30 * 60 * 1000, Date.now() + 60_000]) {
    const snapshot = CardStatus.read(['partial', '4', '5', '6'], at).encode();
    stored.set('snapshot', snapshot);
    expect(form.onAddForm(want)).toEqual(unknown);
    updateForm.mockClear();
    form.onUpdateForm(id);
    expect(updateForm).toHaveBeenCalledWith(id, unknown);
    expect(stored.get('snapshot')).toBe(snapshot);
  }
  form.onRemoveForm(id);
  stored.clear();
});

test('only active cards receive updates, preserving adjacent 64-bit form IDs', async () => {
  const form = new Form();
  updateForm.mockClear();
  const publish = () => publishCards({}, CardStatus.read(['online', '1', '2', '3'], Date.now()));
  await publish();
  const first = '9223372036854775806';
  const second = '9223372036854775807';
  expect(form.onAddForm({ parameters: { identity: first } }).running).toBe('2');
  form.onAddForm({ parameters: { identity: second } });
  form.onRemoveForm(first);
  await publish();
  form.onRemoveForm(second);
  await publish();
  expect(updateForm.mock.calls.map(([id]) => id)).toEqual([second]);
});

test('Float View needs a foreground tap and consent that still belongs to that window', async () => {
  start.mockClear();
  bind.mockClear();
  const task = new TaskFloat();
  const context = { applicationInfo: { accessTokenId: 1 } };
  const window = { getUIContext: () => ({ getPromptAction: () => ({ showToast() {} }) }) };
  const toggle = () => task.toggle(context, new TaskStatus());
  await toggle();
  expect(permission).not.toHaveBeenCalled();
  task.foreground(window);
  await toggle();
  expect(permission).toHaveBeenCalledWith(context, ['ohos.permission.FLOAT_VIEW']);
  expect(start).not.toHaveBeenCalled();
  permission.mockResolvedValue({ authResults: [0] });
  const pending = toggle();
  task.foreground();
  await pending;
  expect(start).not.toHaveBeenCalled();
  task.foreground(window);
  await toggle();
  expect(start).toHaveBeenCalledTimes(1);
  expect(bind).not.toHaveBeenCalled();
});

test('a collapsed Float View follows the current task and releases the ball on close', async () => {
  const task = new TaskFloat();
  const status = new TaskStatus();
  const context = { applicationInfo: { accessTokenId: 1 }, resourceManager: { getStringSync: (id: string) => id } };
  mayBind = true;
  bind.mockClear();
  updateBall.mockClear();
  unbind.mockClear();
  try {
    task.foreground({});
    status.update(['online', '0', '1', '0', 'running'], 1);
    await task.toggle(context, status);
    expect(bind.mock.calls[0][2]).toMatchObject({ content: 'app.string.tasks_running' });
    changed({ state: 1 });
    status.update(['online', '1', '0', '0', 'waiting'], 2);
    task.update(status);
    expect(updateBall).not.toHaveBeenCalled();
    changed({ state: 5 });
    expect(updateBall.mock.calls[0][0]).toMatchObject({ content: 'app.string.float_waiting' });
    status.update(['offline', '0', '0', '0', 'waiting'], 3);
    task.update(status);
    expect(updateBall.mock.calls[1][0]).toMatchObject({ content: 'app.string.float_unknown' });
    await task.close();
    expect(unbind).toHaveBeenCalledTimes(1);
    changed({ state: 5 });
    expect(updateBall).toHaveBeenCalledTimes(2);
  } finally {
    mayBind = false;
  }
});

test('a failed ball binding still starts the authorized Float View', async () => {
  const task = new TaskFloat();
  task.foreground({});
  mayBind = true;
  start.mockClear();
  bind.mockRejectedValueOnce({ code: 801 });
  try {
    await task.toggle({ applicationInfo: { accessTokenId: 1 } }, new TaskStatus());
    expect(start).toHaveBeenCalledTimes(1);
  } finally {
    mayBind = false;
  }
});
