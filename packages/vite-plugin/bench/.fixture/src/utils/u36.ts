export interface Item36 { id: number; label: string; tags: string[]; score: number }

export function format36(value: number, digits = 2): string {
  return value.toFixed(digits).replace(/\B(?=(\d{3})+(?!\d))/g, ',');
}

export function rank36(items: Item36[]): Item36[] {
  return [...items].sort((a, b) => b.score - a.score || a.label.localeCompare(b.label));
}

export function group36<T>(items: T[], key: (item: T) => string): Record<string, T[]> {
  const out: Record<string, T[]> = {};
  for (const item of items) (out[key(item)] ??= []).push(item);
  return out;
}

export const DEFAULTS_36 = Object.freeze({ page: 1, size: 15, sort: 'score' as const });
