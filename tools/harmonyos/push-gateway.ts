import { isPushRoute, pushId } from './project/entry/src/main/ets/pushRoute';

interface Provider {
  projectId: string;
  clientId: string;
  bundle: string;
  category: string;
  language?: 'en' | 'zh-Hans' | 'zh-Hant';
  testMessage?: boolean;
}

const messages = {
  en: { 'needs-you': 'Waiting for you', failed: 'Turn failed', finished: 'Turn finished' },
  'zh-Hans': { 'needs-you': '任务正在等待你处理', failed: '本轮任务失败', finished: '本轮任务已完成' },
  'zh-Hant': { 'needs-you': '任務正在等待你處理', failed: '本輪任務失敗', finished: '本輪任務已完成' },
};

interface Device {
  platform: string;
  env: string;
  bundle: string;
  alert_token: string;
}

interface Notice {
  id: string;
  kind: 'needs-you' | 'finished' | 'failed' | 'clear';
  ttl_s: number;
  sealed: string;
}

export async function deliverHarmony(
  provider: Provider, device: Device, grant: string, notice: Notice,
  sendAuthorized: (url: string, headers: Record<string, string>, body: string) => Promise<Response>,
): Promise<number> {
  if (device.platform !== 'harmonyos' || device.env !== 'production' || !device.alert_token ||
      !provider.bundle || device.bundle !== provider.bundle || !provider.category ||
      !/^\d+$/.test(provider.projectId) || !/^\d+$/.test(provider.clientId)) {
    return 422;
  }
  if (!isPushRoute(notice.id) || notice.id.split('.')[0] !== grant ||
      !['needs-you', 'finished', 'failed', 'clear'].includes(notice.kind) ||
      !Number.isSafeInteger(notice.ttl_s) || notice.ttl_s <= 0) {
    return 400;
  }
  const { kind } = notice;
  const revoke = kind === 'clear';
  const urgent = kind === 'needs-you';
  const token = [device.alert_token];
  const notifyId = pushId(notice.id);
  const path = revoke ? `v1/${provider.clientId}/messages:revoke` : `v3/${provider.projectId}/messages:send`;
  const body = revoke ? { notifyId, token } : {
    payload: {
      notification: {
        category: provider.category,
        title: 'Tern',
        body: messages[provider.language ?? 'en'][kind],
        notifyId,
        foregroundShow: false,
        notificationFlags: { isSoundEnabled: urgent, isVibrationEnabled: urgent },
        clickAction: { actionType: 0, data: { ternPushId: notice.id } },
      },
    },
    target: { token },
    pushOptions: {
      ttl: Math.min(notice.ttl_s, urgent ? 3600 : 600),
      ...(provider.testMessage ? { testMessage: true } : {}),
    },
  };
  try {
    const response = await sendAuthorized(`https://push-api.cloud.huawei.com/${path}`,
      { 'Content-Type': 'application/json', 'push-type': '0' }, JSON.stringify(body));
    if (response.status === 429) return 429;
    if (!response.ok) return 503;
    const result = await response.json() as { code?: string };
    switch (result.code) {
      case '80000000': return 204;
      case '80300007': return 410;
      case '80100001':
      case '80100003':
      case '80300008': return 422;
      default: return 503;
    }
  } catch {
    return 503;
  }
}
