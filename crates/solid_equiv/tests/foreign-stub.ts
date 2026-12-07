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
// M14-P2 (`tests/executes.rs`' `VIEWS`): unseen code that gives an object a prototype whose
// `has` trap throws (`merge`'s `$PROXY in source`), such a prototype, and a `merge` not Solid's.
export const trap = new Proxy({}, { has() { throw new Error("has"); } });
export const poison = (o: object) => { Object.setPrototypeOf(o, trap); };
export const merge = (..._sources: unknown[]) => { throw new Error("not Solid's merge"); };
// M14 P1 (`tests/executes.rs`' `CONTEXTS`): unseen code that unsets a context's default, and a
// context-shaped value another module defines with none.
export const unset = (context: any) => { context.defaultValue = undefined; };
export const Imported: any = { id: Symbol("imported"), defaultValue: undefined };
// M14 K-Provider (`tests/executes.rs`' `PROVIDER_READS`): a `createContext` not Solid's, whose
// "provider" never reads its children.
export const createContext = (_default?: unknown) => (_props: any) => null;
