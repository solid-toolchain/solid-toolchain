import { createSignal } from 'solid-js';
import C0 from '../components/C0';
import C4 from '../components/C4';
import C8 from '../components/C8';
import C12 from '../components/C12';
import C16 from '../components/C16';

export default function R0() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r0">
      <h1>Route 0</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C0 title="Section 0" onPick={setPicked} />
      <C4 title="Section 4" onPick={setPicked} />
      <C8 title="Section 8" onPick={setPicked} />
      <C12 title="Section 12" onPick={setPicked} />
      <C16 title="Section 16" onPick={setPicked} />
    </main>
  );
}
