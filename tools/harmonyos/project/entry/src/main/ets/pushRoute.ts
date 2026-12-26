export function isPushRoute(id: string): boolean {
  const match = /^[-a-zA-Z0-9_]{21}[AQgw]\.pane-([1-9][0-9]{0,16})$/.exec(id);
  if (!match || match[0] !== id) {
    return false;
  }
  const pane = match[1];
  return pane.length < 17 || pane <= '72057594037927935';
}

// Push Kit uses one signed 31-bit notifyId for replacement and revocation.
export function pushId(route: string): number {
  let id = 0;
  for (let i = 0; i < route.length; i++) {
    id = (Math.imul(id, 31) + route.charCodeAt(i)) | 0;
  }
  return id & 0x7fffffff;
}
