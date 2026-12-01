export const log = (s: string) => ((globalThis as any).__log ??= []).push(s);
