import { expect, test } from "bun:test";
import { routeUrl } from "./project/entry/src/main/ets/routes";

test("launcher shortcuts open the four internal destinations and counts open the inbox", async () => {
  expect(routeUrl("inbox")).toBe("tern-internal://inbox");
  const main = import.meta.dir + "/project/entry/src/main/";
  const manifest = (await Bun.file(main + "module.json5").json()).module;
  const bundle = (await Bun.file(import.meta.dir + "/project/AppScope/app.json5").json()).app.bundleName;
  const ability = manifest.abilities.find(a => a.name === manifest.mainElement);
  const profile = ability.metadata.find(m => m.name === "ohos.ability.shortcuts").resource.split(":")[1];
  const { shortcuts } = await Bun.file(main + "resources/base/profile/" + profile + ".json").json();
  const locales = await Promise.all(["base", "zh_CN"].map(async locale =>
    (await Bun.file(main + "resources/" + locale + "/element/string.json").json()).string
  ));
  const urls: (string | undefined)[] = [];
  for (const shortcut of shortcuts) {
    for (const labels of locales) {
      expect(labels.find(s => "$string:" + s.name === shortcut.label)?.value).toBeTruthy();
    }
    const icon = shortcut.icon.split(":")[1];
    expect(await Bun.file(main + "resources/base/media/" + icon + ".svg").exists()).toBe(true);
    expect(shortcut.wants).toHaveLength(1);
    const [want] = shortcut.wants;
    expect(want).toMatchObject({ bundleName: bundle, moduleName: manifest.name, abilityName: ability.name });
    urls.push(routeUrl(want.parameters.ternRoute));
  }
  expect(urls).toEqual(["tern-internal://attention", "tern-internal://terminal", "tern-internal://agent", "tern-internal://scan"]);
});

test("unknown, malformed and executable parameters are ignored", () => {
  for (const value of [undefined, 1, ["agent"], { action: "scan" }, "agent\0", "scan?code=1", "allow-once", "tern://pair?secret"]) {
    expect(routeUrl(value)).toBeUndefined();
  }
});
