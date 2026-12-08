// AUDIT S1 counter-pair: why #389's one-read-per-local stays for the S1 shapes. Two reads of the
// local with a member read of the prop's own value between them (`nested.inner.shout()` then
// `nested.whisper()`; `error.message` then `throw error`): a getter on that value can rewrite what
// the parent's getter reads (`nested={box.n}` compiles to a getter), so B's second `props.key`
// reads a new value and A's local keeps the old. A: destructured; B: `props.key`.
import { Errored } from "solid-js";
const box: any = {};
const other = new Error("boom");
box.e = { get message() { box.e = other; return "x"; } };
const plainInner = { shout: () => "second" };
box.n = { get inner() { box.n = { inner: plainInner, whisper: () => "changed" }; return { shout: () => "first" }; }, whisper: () => "same" };
function Nested(props: { nested: any }) {
  const shout = props.nested.inner.shout();
  const whisper = props.nested.whisper();
  return <p>{shout} {whisper}</p>;
}
function Gate(props: { error: any }) {
  if (props.error.message === "Not authenticated") {
    return <b>login</b>;
  }
  throw props.error;
}
export function App() {
  return (
    <div>
      <Nested nested={box.n} />
      <Errored fallback={(e: any) => <s>caught {String((typeof e === "function" ? e() : e) === other)}</s>}>
        <Gate error={box.e} />
      </Errored>
    </div>
  );
}
