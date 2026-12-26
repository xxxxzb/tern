import { common, WantAgent } from '@kit.AbilityKit';
import { BusinessError } from '@kit.BasicServicesKit';
import { liveViewManager } from '@kit.LiveViewKit';
import { hilog } from '@kit.PerformanceAnalysisKit';

interface State {
  target: string;
  state: string;
  create: boolean;
}

let pending: Promise<void> = Promise.resolve();
let active: liveViewManager.LiveView | undefined;
let target: string | undefined;
let generation = 0;

async function current(id: number): Promise<liveViewManager.LiveView | undefined> {
  try {
    return await liveViewManager.getActiveLiveView(id);
  } catch (error) {
    const code = (error as BusinessError).code;
    if (code === 1003500009 || code === 1003500010) {
      return undefined;
    }
    throw new Error(`Cannot query live view (${code})`);
  }
}

async function stop(id: number): Promise<void> {
  if (active?.id !== id) {
    return;
  }
  target = undefined;
  try {
    const result = await liveViewManager.stopLiveView(active);
    if (result.resultCode !== 0) {
      hilog.warn(0, 'Notifications', 'Live view stop reported %{public}d', result.resultCode);
      return;
    }
    active = undefined;
  } catch (error) {
    const code = (error as BusinessError).code;
    if (code === 1003500009 || code === 1003500010) {
      active = undefined;
      return;
    }
    hilog.warn(0, 'Notifications', 'Cannot end live view (%{public}d)', code);
  }
}

async function show(context: common.UIAbilityContext, id: number, args: string[], version: number,
  agent: (target: string) => Promise<WantAgent>): Promise<void> {
  try {
    const state = JSON.parse(args[2]) as State;
    if (typeof state.create !== 'boolean' || typeof state.target !== 'string' ||
      state.target.length > 512 || !state.target.startsWith('pane:ohos:{') ||
      !state.target.endsWith('}') || (state.state !== 'waiting' && state.state !== 'working')) {
      return;
    }
    if (!state.create && (active?.id !== id || target !== state.target)) {
      return;
    }
    if (!await liveViewManager.isLiveViewEnabled() || version !== generation) {
      return;
    }
    const existing = await current(id);
    if (!existing) {
      active = undefined;
      target = undefined;
    }
    if ((state.create ? existing !== undefined : !existing) || version !== generation) {
      return;
    }
    const resources = context.resourceManager;
    const text = resources.getStringByNameSync(state.state === 'waiting' ? 'live_waiting' : 'live_working');
    const view: liveViewManager.LiveView = {
      id,
      event: args[1],
      isMute: true,
      lifeCycleMode: liveViewManager.LifeCycleMode.AUTO_STOP_WHEN_APP_TERMINATE,
      liveViewData: {
        primary: {
          title: resources.getStringSync(context.applicationInfo.labelId),
          content: [{ text }],
          layoutData: { layoutType: liveViewManager.LayoutType.LAYOUT_TYPE_DEFAULT },
          aliveTime: Number(args[3]) || 180,
          keepTime: 0,
          clickAction: await agent(state.target)
        }
      }
    };
    if (version !== generation) {
      return;
    }
    if (state.create) {
      const main = context.windowStage.getMainWindowSync();
      if (!main.isWindowShowing() || !main.isFocused()) {
        return;
      }
    }
    const result = state.create ? await liveViewManager.startLiveView(view) :
      await liveViewManager.updateLiveView(view);
    if (result.resultCode !== 0) {
      hilog.warn(0, 'Notifications', 'Live view reported %{public}d', result.resultCode);
      if (state.create && await current(id)) {
        active = view;
      }
      await stop(id);
      return;
    }
    active = view;
    target = state.target;
  } catch (error) {
    hilog.warn(0, 'Notifications', 'Cannot show live view (%{public}d)', (error as BusinessError).code);
  }
}

export function liveView(context: common.UIAbilityContext, id: number, op: string, args: string[],
  agent: (target: string) => Promise<WantAgent>): void {
  if (!canIUse('SystemCapability.LiveView.LiveViewService')) {
    return;
  }
  if (op === 'notifyEnd') {
    generation++;
    pending = pending.then(() => stop(id));
  } else if (op === 'notifyLive' && args[1] === 'PROGRESS') {
    const version = generation;
    pending = pending.then(() => show(context, id, args, version, agent));
  }
}

export function stopLiveView(): void {
  generation++;
  pending = pending.then(async () => {
    if (active !== undefined) {
      await stop(active.id);
    }
  });
}
