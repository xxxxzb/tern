interface Profile {
  'bundle-info': { 'bundle-name': string; 'app-identifier'?: string };
  'app-services-capabilities'?: Record<string, unknown>;
  acls?: { 'allowed-acls'?: string[] };
  validity: { 'not-before': number; 'not-after': number };
}

export function checkProfile(
  profile: Profile, permissions: { name: string }[], push: boolean, now = Date.now() / 1000,
): void {
  if (profile['bundle-info']['bundle-name'] !== 'io.github.xxxxzb.tern') {
    throw new Error('Profile belongs to a different bundle.');
  }
  const valid = profile.validity;
  if (!(valid['not-before'] <= now && now < valid['not-after'])) {
    throw new Error('Debug profile is outside its validity period. Renew it in DevEco Studio.');
  }
  const acl = profile.acls?.['allowed-acls'] ?? [];
  for (const { name } of permissions) {
    if (['ohos.permission.FLOAT_VIEW', 'ohos.permission.USE_FLOAT_BALL'].includes(name) && !acl.includes(name)) {
      throw new Error('Signing profile does not grant ' + name);
    }
  }
  if (push && (!profile['bundle-info']['app-identifier'] ||
      !profile['app-services-capabilities']?.['com.huawei.service.push.base_service'])) {
    throw new Error('Enable Push Kit and associate the registered app in DevEco Studio before signing.');
  }
}

if (import.meta.main) {
  const profile = await Bun.file(Bun.argv[2]).json();
  const manifest = await Bun.file('entry/src/main/module.json5').json();
  checkProfile(profile, manifest.module.requestPermissions, !!Bun.env.TERN_OHOS_PUSH_GATEWAY);
}
