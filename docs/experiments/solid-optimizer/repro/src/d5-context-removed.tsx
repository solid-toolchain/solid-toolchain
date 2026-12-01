// D5: a provider the pass removes, with Errored + Loading between it and its readers; a reader in
// the Errored fallback; `#d5fail` makes a child throw (a member read of undefined, no call).
import { createContext, useContext, Errored, Loading } from 'solid-js';
const Theme = createContext<string>('default');
export function CaseD5() {
  return (
    <section id="D5">
      <Theme value="dark">
        <Errored fallback={<b id="D5-err">fallback:{useContext(Theme)}</b>}>
          <Loading fallback={<i>loading</i>}>
            <span id="D5-a">{useContext(Theme)}</span>
            <span id="D5-b">{(globalThis as any).__D5.v}</span>
          </Loading>
        </Errored>
      </Theme>
    </section>
  );
}
