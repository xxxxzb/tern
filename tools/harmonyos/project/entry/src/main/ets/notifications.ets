import { AbilityConstant, common, UIAbility, Want, wantAgent, WantAgent } from '@kit.AbilityKit';
import { BusinessError, deviceInfo } from '@kit.BasicServicesKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { notificationManager } from '@kit.NotificationKit';

import { liveView, stopLiveView } from './liveView';
import { pushClick, refreshPush, registerPush, setGrants, startPush, stopPush } from './push';
import { isPushRoute, pushId } from './pushRoute';

export function startNotifications(ability: UIAbility): void {
  startPush(ability);
}

export function stopNotifications(): void {
  queued.clear();
  stopPush();
  stopLiveView();
}

const clickAction = 'notification.open.';
const flagClosed = 2; // NotificationFlagStatus.TYPE_CLOSE
let pending: Promise<void> = Promise.resolve();
// Invalidate a queued alert as soon as its pane is resolved or updated, even during an await.
const queued = new Map<string, string[]>();

export function notificationClick(want: Want, launch: AbilityConstant.LaunchParam): string | undefined {
  if (launch.launchReasonMessage !== 'ReasonMessage_Notification') {
    return undefined;
  }
  if (!want.action?.startsWith(clickAction)) {
    return pushClick(want);
  }
  const id = want.parameters?.['notificationId'];
  return typeof id === 'string' ? id : undefined;
}

async function open(context: common.UIAbilityContext, label: string, id: number, target: string): Promise<WantAgent> {
  try {
    const ability = context.abilityInfo;
    return await wantAgent.getWantAgent({
      wants: [{
        bundleName: ability.bundleName,
        moduleName: ability.moduleName,
        abilityName: ability.name,
        action: clickAction + label,
        parameters: { notificationId: target }
      }],
      actionType: wantAgent.OperationType.START_ABILITY,
      requestCode: id,
      actionFlags: [wantAgent.WantAgentFlags.CONSTANT_FLAG]
    });
  } catch (error) {
    throw new Error(`Cannot create notification WantAgent (${(error as BusinessError).code})`);
  }
}

async function perform(context: common.UIAbilityContext, op: string, args: string[]): Promise<void> {
  try {
    if (op === 'notifyPermission') {
      if (!await notificationManager.isNotificationEnabled()) {
        try {
          await notificationManager.requestEnableNotification(context);
        } finally {
          refreshPush();
        }
      }
      return;
    }

    if (op === 'notifyRegister') {
      registerPush();
      return;
    }
    const label = args[0];
    const id = Number.parseInt(label.substring(0, 8), 16) & 0x7fffffff;
    if (op === 'notifyRemove') {
      if (isPushRoute(args[1])) {
        await notificationManager.cancel(pushId(args[1]));
      } else {
        await notificationManager.cancel(id, label);
      }
      return;
    }

    if (queued.get(label) !== args || !await notificationManager.isNotificationEnabled()) {
      return;
    }
    const agent = await open(context, label, id, args[1]);
    if (queued.get(label) !== args) {
      return;
    }

    const subtitle = args[3];
    const body = args[4];
    const text = subtitle && body ? `${subtitle}\n${body}` : subtitle || body;
    const silent = args[5] === '1';
    const request: notificationManager.NotificationRequest = {
      id,
      label,
      wantAgent: agent,
      tapDismissed: true,
      notificationSlotType: silent ? notificationManager.SlotType.CONTENT_INFORMATION :
        notificationManager.SlotType.SERVICE_INFORMATION,
      content: {
        notificationContentType: notificationManager.ContentType.NOTIFICATION_CONTENT_BASIC_TEXT,
        normal: {
          title: args[2] && text ? args[2] : context.resourceManager.getStringSync(context.applicationInfo.labelId),
          text: text || args[2]
        }
      }
    };
    if (args[6]) {
      request.groupName = args[6];
    }
    if (deviceInfo.sdkApiVersion >= 23) {
      request.notificationFlags = { lockScreenEnabled: flagClosed };
      if (silent) {
        request.notificationFlags.soundEnabled = flagClosed;
        request.notificationFlags.vibrationEnabled = flagClosed;
        request.notificationFlags.bannerEnabled = flagClosed;
      }
    }
    await notificationManager.publish(request);
  } catch (error) {
    const code = (error as BusinessError).code ?? -1;
    if (op === 'notifyRemove' && code === 1600007) {
      return;
    }
    hilog.error(0x0000, 'Notifications', '%{public}s failed (%{public}d)', op, code);
  } finally {
    if (op === 'notify' && queued.get(args[0]) === args) {
      queued.delete(args[0]);
    }
  }
}

export function notification(context: common.UIAbilityContext, op: string, args: string[]): void {
  if (op === 'notifyGrants') {
    setGrants(args);
    return;
  }
  if (op === 'notifyLive' || op === 'notifyEnd') {
    const id = Number.parseInt(args[0].substring(0, 8), 16) & 0x7fffffff;
    liveView(context, id, op, args, (target: string) => open(context, args[0] + '.' + pushId(target), id, target));
    return;
  }
  if (op !== 'notify' && op !== 'notifyRemove' && op !== 'notifyPermission' && op !== 'notifyRegister') {
    hilog.error(0x0000, 'Notifications', 'Unknown notification operation');
    return;
  }
  if (op === 'notify') {
    queued.set(args[0], args);
  } else if (op === 'notifyRemove') {
    queued.delete(args[0]);
  }
  pending = pending.then(() => perform(context, op, args));
}
