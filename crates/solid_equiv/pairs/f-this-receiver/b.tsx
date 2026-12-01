// Repro F as solid-optimizer inlines it: `(obj.greet)()`, so `this` is `obj`.
const obj = { name: "obj", greet() { return "this=" + ((this as any)?.name ?? String(this)); } };
export function CaseF() {
  return <section id="F"><p id="F-p">{(obj.greet)()}</p></section>;
}
