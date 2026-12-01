// D2: a removable provider with Errored + Loading between it and readers; one reader throws on demand.
import { createContext, useContext, Errored, Loading } from 'solid-js';
import { log } from './log';
const Theme = createContext<string>('default');
function Label() {
  const theme = useContext(Theme);
  log('D2 label theme=' + theme);
  return <span id="D2-label" class={theme}>{theme}</span>;
}
function Thrower() {
  const theme = useContext(Theme);
  if ((globalThis as any).__D2fail) throw new Error('boom ' + theme);
  return <span id="D2-ok">{theme}</span>;
}
export function CaseD2() {
  return (
    <section id="D2">
      <Theme value="dark">
        <Errored fallback={<b id="D2-err">errored</b>}>
          <Loading fallback={<i>loading</i>}>
            <Label />
            <Thrower />
          </Loading>
        </Errored>
      </Theme>
    </section>
  );
}
