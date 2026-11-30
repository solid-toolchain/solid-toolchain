export interface Item46 { id: number; label: string; tags: string[]; score: number }

export function format46(value: number, digits = 2): string {
  return value.toFixed(digits).replace(/\B(?=(\d{3})+(?!\d))/g, ',');
}

export function rank46(items: Item46[]): Item46[] {
  return [...items].sort((a, b) => b.score - a.score || a.label.localeCompare(b.label));
}

export function group46<T>(items: T[], key: (item: T) => string): Record<string, T[]> {
  const out: Record<string, T[]> = {};
  for (const item of items) (out[key(item)] ??= []).push(item);
  return out;
}

export const DEFAULTS_46 = Object.freeze({ page: 4, size: 15, sort: 'score' as const });
