import { createSignal } from 'solid-js';
import C136 from '../components/C136';
import C140 from '../components/C140';
import C144 from '../components/C144';
import C148 from '../components/C148';
import C152 from '../components/C152';

export default function R8() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r8">
      <h1>Route 8</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C136 title="Section 136" onPick={setPicked} />
      <C140 title="Section 140" onPick={setPicked} />
      <C144 title="Section 144" onPick={setPicked} />
      <C148 title="Section 148" onPick={setPicked} />
      <C152 title="Section 152" onPick={setPicked} />
    </main>
  );
}
