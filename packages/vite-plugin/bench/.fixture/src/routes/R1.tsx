import { createSignal } from 'solid-js';
import C17 from '../components/C17';
import C21 from '../components/C21';
import C25 from '../components/C25';
import C29 from '../components/C29';
import C33 from '../components/C33';

export default function R1() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r1">
      <h1>Route 1</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C17 title="Section 17" onPick={setPicked} />
      <C21 title="Section 21" onPick={setPicked} />
      <C25 title="Section 25" onPick={setPicked} />
      <C29 title="Section 29" onPick={setPicked} />
      <C33 title="Section 33" onPick={setPicked} />
    </main>
  );
}
