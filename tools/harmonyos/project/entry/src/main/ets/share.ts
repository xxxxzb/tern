export const SEND_IMAGE = 'ohos.want.action.sendData';

export function externalFile(uri: string, bundle: string): boolean {
  if (uri.length > 4096 || !uri.startsWith('file://') || /[\x00-\x1f\\#]/.test(uri)) {
    return false;
  }
  const slash = uri.indexOf('/', 7);
  const authority = uri.substring(7, slash);
  if (slash <= 7 || !/^[a-zA-Z0-9_][a-zA-Z0-9_.-]*$/.test(authority) ||
    authority.toLowerCase() === bundle.toLowerCase()) {
    return false;
  }
  try {
    const path = decodeURIComponent(uri.substring(slash).split('?')[0]);
    return path.length > 1 && !/[\x00-\x1f\\]|%(?:0[0-9a-f]|1[0-9a-f]|25|2e|2f|5c)/i.test(path) &&
      !path.split('/').some((part: string) => part === '..' || part === '.');
  } catch {
    return false;
  }
}
