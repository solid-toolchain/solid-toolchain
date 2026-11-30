export interface Item33 { id: number; label: string; tags: string[]; score: number }

export function format33(value: number, digits = 2): string {
  return value.toFixed(digits).replace(/\B(?=(\d{3})+(?!\d))/g, ',');
}

export function rank33(items: Item33[]): Item33[] {
  return [...items].sort((a, b) => b.score - a.score || a.label.localeCompare(b.label));
}

export function group33<T>(items: T[], key: (item: T) => string): Record<string, T[]> {
  const out: Record<string, T[]> = {};
  for (const item of items) (out[key(item)] ??= []).push(item);
  return out;
}

export const DEFAULTS_33 = Object.freeze({ page: 5, size: 25, sort: 'score' as const });
