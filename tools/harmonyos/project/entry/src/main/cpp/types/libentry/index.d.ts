export function init(filesDir: string, cacheDir: string, service: (op: string, args: string[]) => void): void;
export function config(density: number, fontScale: number, dark: boolean): void;
export function accessibility(enabled: boolean): void;
export function foreground(active: boolean): void;
export function insets(left: number, top: number, right: number, bottom: number, keyboard: number): void;
export function back(): boolean;
export function lowMemory(): void;
export function stop(): void;
export function answer(id: string, index: number): void;
export function picked(id: string, names: string[], fds: number[]): void;
export function receive(fd: number): boolean;
export function pushEnabled(bundle: string): boolean;
export function pushToken(token: string | undefined, status: number): void;
export function clicked(id: string): void;
export function networkChanged(available: boolean): void;
export function edit(id: string, index: number): void;
export function locale(language: string, clock24: boolean): void;
export function origin(x: number, y: number): void;
export function openUrl(uri: string): void;
export function windowFocus(focused: boolean): void;
export function keyboard(start: number, end: number, duration: number, curve: number,
  a: number, b: number, c: number, d: number): void;
export function keyboardEnd(showing: boolean, height: number): void;
export function key(device: number, code: number, down: boolean, modifiers: number,
  unicode: number, caps: boolean, num: boolean): boolean;
