export interface Item7 { id: number; label: string; tags: string[]; score: number }

export function format7(value: number, digits = 2): string {
  return value.toFixed(digits).replace(/\B(?=(\d{3})+(?!\d))/g, ',');
}

export function rank7(items: Item7[]): Item7[] {
  return [...items].sort((a, b) => b.score - a.score || a.label.localeCompare(b.label));
}

export function group7<T>(items: T[], key: (item: T) => string): Record<string, T[]> {
  const out: Record<string, T[]> = {};
  for (const item of items) (out[key(item)] ??= []).push(item);
  return out;
}

export const DEFAULTS_7 = Object.freeze({ page: 0, size: 20, sort: 'score' as const });
