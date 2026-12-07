// Another module's top-level API (ruling L, `tests/executes.rs`'s anchors): a route factory
// whose result is called, values read and converted, a class constructed, a tuple returned.
export const createX = (path?: string) => (options: any) => ({ path, options, next: () => options });
export const theme = { colors: { gray: { 600: "#666666" } } };
export function rgb(value: string): string {
  return value;
}
export class Thing {
  constructor(public options: any) {}
}
export const pair = () => [1, 2];
export const run = (f: () => void) => f();
