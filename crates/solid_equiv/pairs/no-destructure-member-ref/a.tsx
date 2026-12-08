// #400 review: a `ref` attribute is not passed as written. The compiler drops an object literal
// there (`<Mailbox ref={{ value: v }} />` compiles to `createComponent(Mailbox, {})`), so
// `props.ref` is `undefined`. Destructured (A), the body throws before it logs; main's member fix
// (B) reads `props.ref.value` at the use, so the body logs and the throw moves to the insert.
// The fix is withheld now (no literal path shows through `ref`).
let v = "a";
function Mailbox(props: any) {
  const { value } = props.ref;
  console.log("body");
  return <p>{value}</p>;
}
export function App() {
  return <Mailbox ref={{ value: v }} />;
}
