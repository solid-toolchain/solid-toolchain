export interface Item3 { id: number; label: string; tags: string[]; score: number }

export function format3(value: number, digits = 2): string {
  return value.toFixed(digits).replace(/\B(?=(\d{3})+(?!\d))/g, ',');
}

export function rank3(items: Item3[]): Item3[] {
  return [...items].sort((a, b) => b.score - a.score || a.label.localeCompare(b.label));
}

export function group3<T>(items: T[], key: (item: T) => string): Record<string, T[]> {
  const out: Record<string, T[]> = {};
  for (const item of items) (out[key(item)] ??= []).push(item);
  return out;
}

export const DEFAULTS_3 = Object.freeze({ page: 3, size: 25, sort: 'score' as const });
