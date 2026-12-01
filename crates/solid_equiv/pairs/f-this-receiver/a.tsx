// Repro F (docs/experiments/solid-optimizer/README.md §3): `props.greet()` where the prop is a
// method that reads `this`. As written, `this` is the props object.
const obj = { name: "obj", greet() { return "this=" + ((this as any)?.name ?? String(this)); } };
function Greeter(props: { name: string; greet: () => string }) {
  return <p id="F-p">{props.greet()}</p>;
}
export function CaseF() {
  return <section id="F"><Greeter name="props" greet={obj.greet} /></section>;
}
