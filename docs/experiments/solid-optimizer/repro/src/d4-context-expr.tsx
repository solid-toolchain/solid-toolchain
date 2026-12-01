// D4: expression-bodied readers under Errored + Loading inside a removable provider.
import { createContext, useContext, Errored, Loading } from 'solid-js';
const Theme = createContext<string>('default');
function Label() { return <span id="D4-label">{useContext(Theme)}</span>; }
function Thrower() { return <span id="D4-t">{(globalThis as any).__D4fail ? (() => { throw new Error('boom'); })() : useContext(Theme)}</span>; }
export function CaseD4() {
  return (
    <section id="D4">
      <Theme value="dark">
        <Errored fallback={(e: any) => <b id="D4-err">errored {String(e?.message)}</b>}>
          <Loading fallback={<i>loading</i>}>
            <Label />
            <Thrower />
          </Loading>
        </Errored>
      </Theme>
    </section>
  );
}
