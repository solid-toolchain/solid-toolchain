// #400: a prop passed behind a getter (`inbox={{ value: "a", n: tick() }}`, which the compiler
// finds dynamic: the literal is built again at each read, `tick()` called then). Destructured
// (A), the getter runs once, when the body binds the pattern; main's member fix (B) reads
// `props.inbox.value` at each use, so the getter, and the call beside the path, run once per
// read, after the body. The fix is withheld now (no path is a literal one behind a getter).
let ticks = 0;
function tick() {
  ticks++;
  console.log("tick", ticks);
  return ticks;
}
function Mailbox(props: any) {
  const { value } = props.inbox;
  console.log("body", ticks);
  return (
    <p>
      {value}
      {value}
    </p>
  );
}
export function App() {
  return <Mailbox inbox={{ value: "a", n: tick() }} />;
}
