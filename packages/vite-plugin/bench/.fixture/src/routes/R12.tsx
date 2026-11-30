import { createSignal } from 'solid-js';
import C204 from '../components/C204';
import C208 from '../components/C208';
import C212 from '../components/C212';
import C216 from '../components/C216';
import C220 from '../components/C220';

export default function R12() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r12">
      <h1>Route 12</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C204 title="Section 204" onPick={setPicked} />
      <C208 title="Section 208" onPick={setPicked} />
      <C212 title="Section 212" onPick={setPicked} />
      <C216 title="Section 216" onPick={setPicked} />
      <C220 title="Section 220" onPick={setPicked} />
    </main>
  );
}
