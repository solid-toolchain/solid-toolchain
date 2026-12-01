// D: a context provider with an Errored and a Loading boundary between it and its reader.
import { createContext, useContext, Errored, Loading, createSignal, createMemo } from 'solid-js';
import { log } from './log';
const Theme = createContext<string>('default');
function Label() {
  const theme = useContext(Theme);
  log('D label theme=' + theme);
  return <span id="D-label" class={theme}>{theme}</span>;
}
function Thrower(props: { when: boolean }) {
  const theme = useContext(Theme);
  if (props.when) throw new Error('boom ' + theme);
  return <span id="D-ok">{theme}</span>;
}
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
export function CaseD() {
  const [fail, setFail] = createSignal(false);
  const data = createMemo(async () => { await wait(50); return 'loaded'; });
  return (
    <section id="D">
      <button id="D-fail" onClick={() => setFail(true)}>fail D</button>
      <Theme value="dark">
        <Errored fallback={(e: any) => <b id="D-err">{String(e?.message ?? e)} / {useContext(Theme)}</b>}>
          <Loading fallback={<i id="D-loading">loading</i>}>
            <Label />
            <em id="D-data">{data()}</em>
            <Thrower when={fail()} />
          </Loading>
        </Errored>
      </Theme>
    </section>
  );
}
