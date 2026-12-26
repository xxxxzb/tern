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
        .concat('\nfunction supported() { return true; } function resource(s) { return s; } class TaskStorage { setOrCreate() {} }'),
      loader: 'ts'
    }));
  }
});

const stored = new Map<string, unknown>();
const updates: string[] = [];
const permission = mock(async () => ({ authResults: [-1] }));
const start = mock(async () => {});
mock.module('tasks-@kit.ArkData', () => ({ preferences: {
  StorageType: { GSKV: 1 },
  getPreferencesSync: () => ({
    putSync: (key: string, value: unknown) => stored.set(key, value),
    deleteSync: (key: string) => stored.delete(key),
    getSync: (key: string) => stored.get(key),
    getAllSync: () => Object.fromEntries(stored)
  })
} }));
mock.module('tasks-@kit.FormKit', () => ({
  FormExtensionAbility: class { context = {}; },
  formInfo: { FormParam: { IDENTITY_KEY: 'identity' } },
  formBindingData: { createFormBindingData: (data: object) => data },
  formProvider: { updateForm: async (id: string) => { updates.push(id); } }
}));
mock.module('tasks-@kit.PerformanceAnalysisKit', () => ({ hilog: { warn() {} } }));
mock.module('tasks-@kit.ArkUI', () => ({ floatView: {
  isFloatViewEnabled: () => true,
  FloatViewTemplateType: { ROUNDED_RECTANGLE: 1 },
  create: async () => ({ onStateChange() {}, setUIContext: async () => {}, start })
} }));
mock.module('tasks-@kit.AbilityKit', () => ({ abilityAccessCtrl: {
  GrantStatus: { PERMISSION_GRANTED: 0 },
  createAtManager: () => ({ checkAccessTokenSync: () => -1, requestPermissionsFromUser: permission })
} }));

const { publishCards } = await import('./project/entry/src/main/ets/surfaces/cards.ets');
const { default: Form } = await import('./project/entry/src/main/ets/surfaces/TaskFormAbility.ets');
const { TaskFloat } = await import('./project/entry/src/main/ets/surfaces/TaskFloat.ets');

test('only active cards receive updates, preserving adjacent 64-bit form IDs', async () => {
  const form = new Form();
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
  expect(updates).toEqual([second]);
});

test('Float View needs a foreground tap and consent that still belongs to that window', async () => {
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
});
