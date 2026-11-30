import { createSignal } from 'solid-js';
import C102 from '../components/C102';
import C106 from '../components/C106';
import C110 from '../components/C110';
import C114 from '../components/C114';
import C118 from '../components/C118';

export default function R6() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r6">
      <h1>Route 6</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C102 title="Section 102" onPick={setPicked} />
      <C106 title="Section 106" onPick={setPicked} />
      <C110 title="Section 110" onPick={setPicked} />
      <C114 title="Section 114" onPick={setPicked} />
      <C118 title="Section 118" onPick={setPicked} />
    </main>
  );
}
