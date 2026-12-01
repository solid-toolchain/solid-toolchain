// D3: provider whose value a boundary's fallback (rendered by Errored, not visible JSX) would read.
import { createContext, useContext, Errored } from 'solid-js';
const Theme = createContext<string>('default');
function Reader() { const t = useContext(Theme); return <span id="D3-r">{t}</span>; }
function Boom(): any { throw new Error('x'); }
function Fallback() { const t = useContext(Theme); return <b id="D3-fb">{t}</b>; }
export function CaseD3() {
  return <section id="D3"><Theme value="dark"><Reader /><Errored fallback={<Fallback />}><Boom /></Errored></Theme></section>;
}
