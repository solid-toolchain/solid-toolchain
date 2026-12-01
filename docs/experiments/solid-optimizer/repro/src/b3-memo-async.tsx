// B3: an object-producing memo over an async memo, read once in JSX under <Loading>.
import { createMemo, Loading } from 'solid-js';
import { log } from './log';
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
export function CaseB3() {
  const data = createMemo(async () => { await wait(30); return 'x'; });
  const style = createMemo(() => { return { title: data() }; });
  const label = () => (log('B3 label'), 'L:' + data());
  return <section id="B3"><Loading fallback={<i id="B3-l">loading</i>}><p id="B3-p" title={style().title}>{label()}</p></Loading></section>;
}
