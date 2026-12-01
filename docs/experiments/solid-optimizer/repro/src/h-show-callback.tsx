// H: <Show> with a callback child (non-keyed) lowered to a ternary that re-reads `when`;
// the value goes object -> other object -> null. Also <Switch>/<Match> with a callback.
import { createSignal, Show, Switch, Match } from 'solid-js';
import { log } from './log';
type U = { name: string } | null;
export function CaseH() {
  const [user, setUser] = createSignal<U>({ name: 'ann' });
  const [mode, setMode] = createSignal<U>({ name: 'm1' });
  return (
    <section id="H">
      <button id="H-bob" onClick={() => setUser({ name: 'bob' })}>bob</button>
      <button id="H-null" onClick={() => setUser(null)}>null</button>
      <button id="H-mnull" onClick={() => setMode(null)}>mode null</button>
      <Show when={user()} fallback={<i id="H-fb">nobody</i>}>{(u) => <b id="H-b">{(log('H read'), u().name)}</b>}</Show>
      <Switch fallback={<i>no mode</i>}><Match when={mode()}>{(m) => <em id="H-m">{m().name}</em>}</Match></Switch>
    </section>
  );
}
