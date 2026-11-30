// Static values follow scoping and JavaScript's initialization (batch 7): a loop head, a
// parameter or a `catch` parameter shadows the module constant of the same name; a `var` is never
// folded (here its declarator does not run); a function declaration is hoisted.
const item = "module";
export function List() {
  const out = [];
  for (const item of ["a", "b"]) out.push(<b>{item}</b>);
  return <p>{out}</p>;
}
export function Param(item: string) {
  return <p>{item}</p>;
}
export function Caught() {
  try {
    throw "c";
  } catch (item) {
    return <p>{item}</p>;
  }
}
export function Branch(c: boolean) {
  if (c) {
    var a = "x";
  }
  return <p>[{a}]</p>;
}
export const button = <button onClick={handle}>{item}</button>;
function handle() {}
