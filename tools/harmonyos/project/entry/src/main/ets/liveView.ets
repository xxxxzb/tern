import { common, WantAgent } from '@kit.AbilityKit';
import { BusinessError } from '@kit.BasicServicesKit';
import { liveViewManager } from '@kit.LiveViewKit';
import { hilog } from '@kit.PerformanceAnalysisKit';

interface State {
  target: string;
  state: string;
}

let pending: Promise<void> = Promise.resolve();
let active: number | undefined;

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

async function stop(id: number, keep: number): Promise<void> {
  try {
    const view = await current(id);
    if (view) {
      view.sequence = undefined;
      view.isMute = true;
      view.liveViewData.primary.keepTime = keep;
      await liveViewManager.stopLiveView(view);
    }
    if (active === id) {
      active = undefined;
    }
  } catch (error) {
    hilog.warn(0, 'Notifications', 'Cannot end live view (%{public}d)', (error as BusinessError).code);
  }
}

async function show(context: common.UIAbilityContext, id: number, args: string[],
  agent: (target: string) => Promise<WantAgent>): Promise<void> {
  try {
    const state = JSON.parse(args[2]) as State;
    if (typeof state.target !== 'string' || state.target.length > 512 || !state.target.startsWith('pane:ohos:{') ||
      !state.target.endsWith('}') || (state.state !== 'waiting' && state.state !== 'working')) {
      return;
    }
    if (!await liveViewManager.isLiveViewEnabled()) {
      return;
    }
    const resources = context.resourceManager;
    const text = resources.getStringByNameSync(state.state === 'waiting' ? 'live_waiting' : 'live_working');
    const view: liveViewManager.LiveView = {
      id,
      event: args[1],
      isMute: args[4] !== '1',
      lifeCycleMode: liveViewManager.LifeCycleMode.AUTO_STOP_WHEN_APP_TERMINATE,
      liveViewData: {
        primary: {
          title: resources.getStringSync(context.applicationInfo.labelId),
          content: [{ text }],
          aliveTime: Number(args[3]) || 28800,
          keepTime: 0,
          clickAction: await agent(state.target)
        }
      }
    };
    const result = await current(id) ? await liveViewManager.updateLiveView(view) :
      await liveViewManager.startLiveView(view);
    if (result.resultCode !== 0) {
      hilog.warn(0, 'Notifications', 'Live view reported %{public}d', result.resultCode);
    }
    active = id;
  } catch (error) {
    hilog.warn(0, 'Notifications', 'Cannot show live view (%{public}d)', (error as BusinessError).code);
  }
}

export function liveView(context: common.UIAbilityContext, id: number, op: string, args: string[],
  agent: (target: string) => Promise<WantAgent>): void {
  if (!canIUse('SystemCapability.LiveView.LiveViewService')) {
    return;
  }
  pending = pending.then(async () => {
    if (op === 'notifyEnd') {
      await stop(id, Number(args[2]));
    } else {
      await show(context, id, args, agent);
    }
  });
}

export function stopLiveView(): void {
  pending = pending.then(async () => {
    if (active !== undefined) {
      await stop(active, 0);
    }
  });
}
