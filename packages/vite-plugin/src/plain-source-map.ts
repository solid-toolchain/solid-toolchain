/**
 * What `JSON.parse(JSON.stringify(map))` returns for a map `remapping` built,
 * without the text in between: own enumerable fields in their order, those
 * holding `undefined` (or a function or symbol) left out, every other value
 * a string, a boolean, `null`, a finite number (a non-finite one becomes
 * `null`) or a fresh array of those (a hole or `undefined` entry becomes
 * `null`). Anything else — a nested object, a `toJSON`, a bigint — takes the
 * JSON round trip itself, so the result is the same in every case.
 */
export function plainSourceMap(map: object): Record<string, unknown> {
  if (typeof (map as { toJSON?: unknown }).toJSON === 'function') return roundTrip(map);
  const out: Record<string, unknown> = {};
  for (const key of Object.keys(map)) {
    const value = (map as Record<string, unknown>)[key];
    if (value === undefined || typeof value === 'function' || typeof value === 'symbol') continue;
    if (Array.isArray(value)) {
      const items: unknown[] = new Array(value.length);
      for (let i = 0; i < value.length; i++) {
        const item = jsonPrimitive(value[i], true);
        if (item === UNSUPPORTED) return roundTrip(map);
        items[i] = item;
      }
      out[key] = items;
      continue;
    }
    const item = jsonPrimitive(value, false);
    if (item === UNSUPPORTED) return roundTrip(map);
    out[key] = item;
  }
  return out;
}

const UNSUPPORTED = Symbol('unsupported');

function jsonPrimitive(value: unknown, inArray: boolean): unknown {
  switch (typeof value) {
    case 'string':
    case 'boolean':
      return value;
    case 'number':
      return Number.isFinite(value) ? value : null;
    case 'undefined':
    case 'function':
    case 'symbol':
      // Only reached inside an array, where JSON writes `null`.
      return inArray ? null : UNSUPPORTED;
    default:
      return value === null ? null : UNSUPPORTED;
  }
}

function roundTrip(map: object): Record<string, unknown> {
  return JSON.parse(JSON.stringify(map));
}
