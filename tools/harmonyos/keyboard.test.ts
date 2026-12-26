import { beforeEach, expect, mock, test } from "bun:test";

const calls: unknown[][] = [];
const events = new Map<string, (event: unknown) => void>();
let recent = false;
let height = 0;
const platform = {
	windowFocus: (value: boolean) => calls.push(["focus", value]),
	keyboard: (...args: number[]) => calls.push(["move", ...args]),
	keyboardEnd: (shown: boolean, px: number) => calls.push(["end", shown, px]),
	key: (...args: unknown[]) => {
		calls.push(["key", ...args]);
		return true;
	},
};
const win = {
	on: (name: string, handler: (event: unknown) => void) => events.set(name, handler),
	off: (name: string) => events.delete(name),
	isFocused: () => true,
	getWindowProperties: () => ({ windowRect: { left: 100, top: 250, width: 900, height: 1100 } }),
	getWindowAvoidArea: () => ({ bottomRect: { height } }),
};
const api = {
	WindowEventType: { WINDOW_ACTIVE: 2, WINDOW_INACTIVE: 3 },
	FocusChangeReason: { CLICK: 1 },
	AvoidAreaType: { TYPE_KEYBOARD: 4 },
};

mock.module("@kit.ArkUI", () => ({ window: api }));
mock.module("@kit.BasicServicesKit", () => ({
	deviceInfo: { apiAvailable: (version: string) => recent && version === "26.0.1" },
}));
mock.module("@kit.PerformanceAnalysisKit", () => ({ hilog: { warn() {} } }));
mock.module("libentry.so", () => ({ default: platform }));
Object.assign(globalThis, { KeyType: { Down: 0, Up: 1, CANCEL: 3 }, KeySource: { Keyboard: 1 } });
Bun.plugin({
	name: "keyboard-arkts",
	setup(build) {
		build.onLoad({ filter: /keyboard\.ets$/ }, async ({ path }) => ({
			contents: await Bun.file(path).text(),
			loader: "ts",
		}));
	},
});
const { KeyboardWindow, dispatchKey } = await import("./project/entry/src/main/ets/keyboard.ets");

beforeEach(() => {
	events.clear();
	calls.length = 0;
	recent = false;
	height = 0;
});

test("26.0.0 focus follows active/inactive, leaving other lifecycle events alone", () => {
	const instance = new KeyboardWindow(win);
	const listener = events.get("windowEvent")!;
	for (const state of [3, 1, 4, 2]) listener(state);
	expect(calls).toEqual([["focus", true], ["focus", false], ["focus", true]]);
	instance.close();
	listener(2);
	expect(calls.at(-1)).toEqual(["focus", false]);
	expect(events.size).toBe(0);
});

test("on click a returning window reconciles the actual keyboard, even after a failed subscription", () => {
	recent = true;
	height = 410;
	const instance = new KeyboardWindow({
		...win,
		onWindowFocusStateChange: (listener: (event: unknown) => void) => events.set("focus", listener),
		offWindowFocusStateChange: () => events.delete("focus"),
		on: (name: string, listener: (event: unknown) => void) => {
			if (name === "keyboardWillShow") throw new Error("unsupported");
			win.on(name, listener);
		},
	});
	events.get("focus")!({ isFocused: false, focusChangeReason: 0 });
	events.get("focus")!({ isFocused: true, focusChangeReason: 1 });
	expect(calls).toEqual([["focus", true], ["focus", false], ["focus", true], ["end", true, 410]]);
	instance.close();
	expect(events.size).toBe(0);
});

test("a rejected 26.0.1 focus listener falls back to window events", () => {
	recent = true;
	const instance = new KeyboardWindow({
		...win,
		onWindowFocusStateChange: () => { throw new Error("unsupported"); },
	});
	events.get("windowEvent")!(3);
	expect(calls.at(-1)).toEqual(["focus", false]);
	instance.close();
});

test("split window moves by the overlapping pixels, then uses the actual avoid area", () => {
	const instance = new KeyboardWindow(win);
	const offscreen = { left: 0, top: 1800, width: 1200, height: 800 };
	const fixed = { ...offscreen, top: 1000 };
	events.get("keyboardWillShow")!({
		beginRect: offscreen, endRect: fixed, animated: true,
		config: { duration: 220, curve: 2, param: [0.2, 0, 0.4, 1] },
	});
	height = 360;
	events.get("keyboardDidShow")!({});
	events.get("keyboardWillHide")!({ beginRect: fixed, endRect: offscreen, animated: false });
	height = 0;
	events.get("keyboardDidHide")!({});
	expect(calls.slice(1)).toEqual([
		["move", 0, 350, 220, 2, 0.2, 0, 0.4, 1],
		["end", true, 360],
		["move", 350, 0, 0, 0, 0, 0, 0, 0],
		["end", false, 0],
	]);
	instance.close();
});

test("the floating panel itself never reserves the bottom of the window", () => {
	const instance = new KeyboardWindow(win);
	const floating = { left: 150, top: 500, width: 500, height: 200 };
	events.get("keyboardWillShow")!({ beginRect: floating, endRect: floating });
	expect(calls.at(-1)?.slice(0, 3)).toEqual(["move", 0, 0]);
	instance.close();
});

test("hardware strokes carry the layout value, modifiers and releases once", () => {
	const key = {
		keySource: 1, type: 0, deviceId: 7, keyCode: 2033, unicode: 97,
		getModifierKeyState: ([key]: string[]) => key === "Ctrl",
	};
	expect(dispatchKey({ ...key, keySource: 2 })).toBe(false);
	expect(dispatchKey(key)).toBe(true);
	expect(dispatchKey({ ...key, type: 3 })).toBe(true);
	expect(calls).toEqual([
		["key", 7, 2033, true, 1, 97, false, true],
		["key", 7, 2033, false, 1, 97, false, true],
	]);
});

test("foreground can still receive input when neither focus API is available", () => {
	const instance = new KeyboardWindow({
		...win,
		isFocused: () => false,
		on: () => { throw new Error("unsupported"); },
	});
	expect(calls).toEqual([["focus", true]]);
	instance.close();
});

test("an unreadable modifier state cannot type a shortcut as text or strand a released key", () => {
	const key = {
		keySource: 1, type: 0, deviceId: 7, keyCode: 2019, unicode: 99,
		getModifierKeyState: () => { throw new Error("unsupported"); },
	};
	expect(dispatchKey(key)).toBe(false);
	expect(dispatchKey({ ...key, type: 1 })).toBe(true);
	expect(calls).toEqual([["key", 7, 2019, false, 0, 99, false, true]]);
});

test("missing modifier support cannot turn Ctrl+C into a plain c, but still releases the key", () => {
	const key = { keySource: 1, type: 0, deviceId: 2, keyCode: 2019, unicode: 99 };
	expect(dispatchKey(key)).toBe(false);
	expect(dispatchKey({ ...key, type: 3 })).toBe(true);
	expect(calls).toEqual([["key", 2, 2019, false, 0, 99, false, true]]);
});

test("Shift+Tab and repeated Backspace reach native dispatch without coalescing", () => {
	const key = {
		keySource: 1, deviceId: 4, keyCode: 2049, type: 0,
		getModifierKeyState: ([key]: string[]) => key === "Shift",
	};
	dispatchKey(key);
	dispatchKey({ ...key, type: 1 });
	const backspace = { ...key, keyCode: 2055, getModifierKeyState: () => false };
	dispatchKey(backspace);
	dispatchKey(backspace);
	dispatchKey({ ...backspace, type: 1 });
	expect(calls).toEqual([
		["key", 4, 2049, true, 2, 0, false, true],
		["key", 4, 2049, false, 2, 0, false, true],
		["key", 4, 2055, true, 0, 0, false, true],
		["key", 4, 2055, true, 0, 0, false, true],
		["key", 4, 2055, false, 0, 0, false, true],
	]);
});
