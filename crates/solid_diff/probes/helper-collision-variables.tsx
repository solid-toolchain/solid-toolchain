// Issue #359's twin for the generated variables: a module spelling `_tmpl$`, `_el$`, `_v$` and
// `_self$` (top level, in the component, as a parameter, in a class) gets them numbered past
// its names (`_tmpl$2`, `_el$2`), here as in official 2.0.3.
declare const a: () => string, b: () => string;
const _tmpl$ = b();
export function Vars(props: { v: string }, _v$ = b()) {
  const _el$ = b();
  return (
    <div title={a()}>
      {props.v}
      {_tmpl$}
      {_el$}
      {_v$}
      {a()}
    </div>
  );
}
export class Box {
  _self$ = b();
  x = b();
  render() {
    const _self$ = b();
    return <p>{this.x}{_self$}</p>;
  }
}
export const Boxed = () => new Box().render();
