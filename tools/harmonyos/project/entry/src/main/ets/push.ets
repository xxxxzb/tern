import { UIAbility, Want } from '@kit.AbilityKit';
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

let enabled = false;
let requested = false;
let revision = 0;
let grants: string[] = [];

export function setGrants(ids: string[]): void {
  grants = ids;
}

export function pushClick(want: Want): string | undefined {
  const id = want.parameters?.['ternPushId'];
  return enabled && typeof id === 'string' && isPushRoute(id) ? id : undefined;
}

function received(payload: pushCommon.PushPayload): void {
  if (!enabled || !payload.data || payload.data.length > 8192) {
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
  if (enabled && requested) {
    registerPush(token);
  }
}

export async function registerPush(updated?: string): Promise<void> {
  if (!enabled) {
    tern.pushToken();
    return;
  }
  requested = true;
  const current = ++revision;
  try {
    const allowed = await notificationManager.isNotificationEnabled();
    if (current !== revision) {
      return;
    }
    const token = allowed ? (updated ?? await pushService.getToken()) : undefined;
    if (current === revision) {
      tern.pushToken(token);
    }
  } catch {
    if (current === revision) {
      tern.pushToken();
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
    return;
  }
  try {
    pushService.receiveMessage('DEFAULT', ability, received);
    pushService.on('tokenUpdate', ability, rotated);
    enabled = true;
  } catch {
    hilog.warn(0, 'Notifications', 'Push Kit unavailable');
  }
}

export function stopPush(): void {
  if (enabled) {
    enabled = false;
    revision++;
    requested = false;
    grants = [];
    try {
      pushService.off('tokenUpdate', rotated);
    } catch {
      hilog.warn(0, 'Notifications', 'Cannot remove token listener');
    }
  }
}
