// `when` going from one truthy value to another: a lowered `<Show>` memoizes `!!when`, as the
// non-keyed component does, so its body (a ref, a component, a callback's body) is created once.
import { Show, createSignal, onCleanup } from "solid-js";
let created = 0;
function Child(props: { id: string }) {
  console.log(`child ${props.id} ${++created}`);
  onCleanup(() => console.log(`child ${props.id} cleanup`));
  return <em>{props.id}</em>;
}
export function Swap() {
  const [user, setUser] = createSignal<{ name: string }>({ name: "a" });
  const [count, setCount] = createSignal(0);
  return (
    <div>
      <button onClick={() => { setUser({ name: "b" }); setCount(count() + 1); }}>next</button>
      <Show when={user()}><b ref={() => console.log(`ref ${++created}`)}>static</b></Show>
      <Show when={user()}><Child id="jsx" />{count()}</Show>
      <Show when={user()}>{(u) => <><Child id="callback" /><u>{u().name}</u></>}</Show>
      <Show when={user()} fallback={<i>none</i>}><s>{user().name}</s></Show>
    </div>
  );
}
