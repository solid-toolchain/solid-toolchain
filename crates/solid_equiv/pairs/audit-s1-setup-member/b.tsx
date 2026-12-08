// AUDIT S1 (tanstack serialization-adapters data.tsx `RenderNestedData`; start `_authed.tsx`
// `errorComponent` x3): every read of the destructured local is in the component's setup, through
// a member or a method of a module class, after a call of module code that writes nothing. So
// `props.key` read at the same place reads the same value: the setup's snapshot is the same in
// both forms, after the parent's value changes too. A: destructured (the corpus); B: `props.key`.
import { Errored, createSignal } from "solid-js";
class Inner {
  constructor(public value: string) {}
  shout() {
    return this.value.toUpperCase();
  }
}
class Outer {
  constructor(public inner: Inner) {}
  whisper() {
    return this.inner.value.toLowerCase();
  }
}
const make = (value: string) => new Outer(new Inner(value));
function Nested(props: { nested: Outer }) {
  {
    const local = make("Local");
    const expected = local.inner.shout();
    const shout = props.nested.inner.shout();
    const whisper = props.nested.whisper();
    return (
      <p>
        {expected} {shout} {whisper}
      </p>
    );
  }
}
function Gate(props: { error: Error }) {
  if (props.error.message === "Not authenticated") {
    return <b>login</b>;
  }
  throw props.error;
}
export function App() {
  const [data, setData] = createSignal(make("First"));
  const [error, setError] = createSignal(new Error("Not authenticated"));
  const [thrown, setThrown] = createSignal(new Error("boom"));
  return (
    <div>
      <Nested nested={data()} />
      <Errored fallback={(e: any) => <s>caught {String((typeof e === "function" ? e() : e)?.message)}</s>}>
        <Gate error={error()} />
      </Errored>
      <button onClick={() => setData(make("Second"))}>data</button>
      <Errored fallback={(e: any) => <s>caught {String((typeof e === "function" ? e() : e)?.message)}</s>}>
        <Gate error={thrown()} />
      </Errored>
      <button onClick={() => setError(new Error("other"))}>error</button>
      <button onClick={() => setThrown(new Error("Not authenticated"))}>thrown</button>
    </div>
  );
}
