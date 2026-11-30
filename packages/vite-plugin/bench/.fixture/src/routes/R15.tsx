import { createSignal } from 'solid-js';
import C255 from '../components/C255';
import C259 from '../components/C259';
import C263 from '../components/C263';
import C267 from '../components/C267';
import C271 from '../components/C271';

export default function R15() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r15">
      <h1>Route 15</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C255 title="Section 255" onPick={setPicked} />
      <C259 title="Section 259" onPick={setPicked} />
      <C263 title="Section 263" onPick={setPicked} />
      <C267 title="Section 267" onPick={setPicked} />
      <C271 title="Section 271" onPick={setPicked} />
    </main>
  );
}
