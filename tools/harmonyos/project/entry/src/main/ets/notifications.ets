import { AbilityConstant, common, Want, wantAgent } from '@kit.AbilityKit';
import { BusinessError, deviceInfo } from '@kit.BasicServicesKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { notificationManager } from '@kit.NotificationKit';

const clickAction = 'notification.open.';
const flagClosed = 2; // NotificationFlagStatus.TYPE_CLOSE
let pending: Promise<void> = Promise.resolve();

export function notificationClick(want: Want, launch: AbilityConstant.LaunchParam): string | undefined {
  if (launch.launchReasonMessage !== 'ReasonMessage_Notification' || !want.action?.startsWith(clickAction)) {
    return undefined;
  }
  const id = want.parameters?.['notificationId'];
  return typeof id === 'string' ? id : undefined;
}

async function perform(context: common.UIAbilityContext, op: string, args: string[]): Promise<void> {
  try {
    if (op === 'notifyPermission') {
      if (!await notificationManager.isNotificationEnabled()) {
        await notificationManager.requestEnableNotification(context);
      }
      return;
    }

    const label = args[0];
    const id = Number.parseInt(label.substring(0, 8), 16) & 0x7fffffff;
    if (op === 'notifyRemove') {
      await notificationManager.cancel(id, label);
      return;
    }

    const ability = context.abilityInfo;
    const agent = await wantAgent.getWantAgent({
      wants: [{
        bundleName: ability.bundleName,
        moduleName: ability.moduleName,
        abilityName: ability.name,
        action: clickAction + label,
        parameters: { notificationId: args[1] }
      }],
      actionType: wantAgent.OperationType.START_ABILITY,
      requestCode: id,
      actionFlags: [wantAgent.WantAgentFlags.CONSTANT_FLAG]
    });
    if (!agent) {
      hilog.error(0x0000, 'Notifications', 'Cannot create notification WantAgent');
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
  }
}

export function notification(context: common.UIAbilityContext, op: string, args: string[]): void {
  if (op !== 'notify' && op !== 'notifyRemove' && op !== 'notifyPermission') {
    hilog.error(0x0000, 'Notifications', 'Unknown notification operation');
    return;
  }
  pending = pending.then(() => perform(context, op, args));
}
