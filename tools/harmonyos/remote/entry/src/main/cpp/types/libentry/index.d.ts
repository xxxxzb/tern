export * from './stencil';

export function setScanner(request: () => void): void;
export function openUrl(url: string): boolean;
export function networkChanged(available: boolean): void;
