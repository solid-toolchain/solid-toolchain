import { createSignal } from 'solid-js';
import C357 from '../components/C357';
import C361 from '../components/C361';
import C365 from '../components/C365';
import C369 from '../components/C369';
import C373 from '../components/C373';

export default function R21() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r21">
      <h1>Route 21</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C357 title="Section 357" onPick={setPicked} />
      <C361 title="Section 361" onPick={setPicked} />
      <C365 title="Section 365" onPick={setPicked} />
      <C369 title="Section 369" onPick={setPicked} />
      <C373 title="Section 373" onPick={setPicked} />
    </main>
  );
}
