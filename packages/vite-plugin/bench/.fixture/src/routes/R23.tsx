import { createSignal } from 'solid-js';
import C391 from '../components/C391';
import C395 from '../components/C395';
import C399 from '../components/C399';

export default function R23() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r23">
      <h1>Route 23</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C391 title="Section 391" onPick={setPicked} />
      <C395 title="Section 395" onPick={setPicked} />
      <C399 title="Section 399" onPick={setPicked} />
    </main>
  );
}
