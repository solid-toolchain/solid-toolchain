import { createSignal } from 'solid-js';
import C272 from '../components/C272';
import C276 from '../components/C276';
import C280 from '../components/C280';
import C284 from '../components/C284';
import C288 from '../components/C288';

export default function R16() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r16">
      <h1>Route 16</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C272 title="Section 272" onPick={setPicked} />
      <C276 title="Section 276" onPick={setPicked} />
      <C280 title="Section 280" onPick={setPicked} />
      <C284 title="Section 284" onPick={setPicked} />
      <C288 title="Section 288" onPick={setPicked} />
    </main>
  );
}
