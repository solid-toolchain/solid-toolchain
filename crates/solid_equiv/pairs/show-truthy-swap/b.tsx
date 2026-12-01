// a.tsx with the `<Show>`s kept as the component (a local alias is not lowered).
import { Show, createSignal, onCleanup } from "solid-js";
const KeptShow = Show;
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
      <KeptShow when={user()}><b ref={() => console.log(`ref ${++created}`)}>static</b></KeptShow>
      <KeptShow when={user()}><Child id="jsx" />{count()}</KeptShow>
      <KeptShow when={user()}>{(u) => <><Child id="callback" /><u>{u().name}</u></>}</KeptShow>
      <KeptShow when={user()} fallback={<i>none</i>}><s>{user().name}</s></KeptShow>
    </div>
  );
}
