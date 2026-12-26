import { UIAbility, Want } from '@kit.AbilityKit';
import { BusinessError } from '@kit.BasicServicesKit';
import { pushCommon, pushService } from '@kit.PushKit';
import { notificationManager } from '@kit.NotificationKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import tern from 'libentry.so';
import { isPushRoute, pushId } from './pushRoute';

interface PushData {
  ternPushId?: string;
}

interface PushAction {
  data?: PushData;
}

interface Alert {
  clickAction?: PushAction;
}

interface Message {
  notification?: Alert;
}

// Positive values are SDK error codes. Keep in sync with push_result in notifications.rs.
enum PushStatus {
  Ok = 0,
  Disabled = -1,
  Denied = -2,
  Failed = -3
}

function failureCode(error: BusinessError): number {
  const code = error?.code;
  return Number.isInteger(code) && code > 0 && code <= 0x7fffffff ? code : PushStatus.Failed;
}

let serviceStatus: number = PushStatus.Disabled;
let requested = false;
let revision = 0;
let grants: string[] = [];

export function setGrants(ids: string[]): void {
  grants = ids;
}

export function pushClick(want: Want): string | undefined {
  const id = want.parameters?.['ternPushId'];
  return serviceStatus !== PushStatus.Disabled && typeof id === 'string' && isPushRoute(id) ? id : undefined;
}

function received(payload: pushCommon.PushPayload): void {
  if (serviceStatus !== PushStatus.Ok || !payload.data || payload.data.length > 8192) {
    return;
  }
  try {
    const message = JSON.parse(payload.data) as Message;
    const id = message.notification?.clickAction?.data?.ternPushId;
    if (typeof id !== 'string' || !isPushRoute(id) || !grants.includes(id.split('.')[0])) {
      return;
    }
    // The foreground inbox owns the new event. Remove a previous background alert without navigating.
    notificationManager.cancel(pushId(id)).catch(() => {});
  } catch {
    hilog.warn(0, 'Notifications', 'Invalid push payload');
  }
}

function rotated(token: string): void {
  if (serviceStatus === PushStatus.Ok && requested) {
    registerPush(token);
  }
}

export async function registerPush(updated?: string): Promise<void> {
  if (serviceStatus !== PushStatus.Ok) {
    tern.pushToken(undefined, serviceStatus);
    return;
  }
  requested = true;
  const current = ++revision;
  try {
    const allowed = await notificationManager.isNotificationEnabled();
    if (current !== revision) {
      return;
    }
    if (!allowed) {
      tern.pushToken(undefined, PushStatus.Denied);
      return;
    }
    const token = updated ?? await pushService.getToken();
    if (current === revision) {
      tern.pushToken(token, PushStatus.Ok);
    }
  } catch (error) {
    if (current === revision) {
      tern.pushToken(undefined, failureCode(error as BusinessError));
    }
  }
}

export function refreshPush(): void {
  if (requested) {
    registerPush();
  }
}

export function startPush(ability: UIAbility): void {
  if (!tern.pushEnabled(ability.context.abilityInfo.bundleName) || !canIUse('SystemCapability.Push.PushService')) {
    serviceStatus = PushStatus.Disabled;
    return;
  }
  try {
    pushService.receiveMessage('DEFAULT', ability, received);
    pushService.on('tokenUpdate', ability, rotated);
    serviceStatus = PushStatus.Ok;
  } catch (error) {
    serviceStatus = failureCode(error as BusinessError);
  }
}

export function stopPush(): void {
  const listening = serviceStatus === PushStatus.Ok;
  serviceStatus = PushStatus.Disabled;
  revision++;
  requested = false;
  grants = [];
  if (listening) {
    try {
      pushService.off('tokenUpdate', rotated);
    } catch {
      hilog.warn(0, 'Notifications', 'Cannot remove token listener');
    }
  }
}
