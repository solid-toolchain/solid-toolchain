import { createSignal } from 'solid-js';
import C51 from '../components/C51';
import C55 from '../components/C55';
import C59 from '../components/C59';
import C63 from '../components/C63';
import C67 from '../components/C67';

export default function R3() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r3">
      <h1>Route 3</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C51 title="Section 51" onPick={setPicked} />
      <C55 title="Section 55" onPick={setPicked} />
      <C59 title="Section 59" onPick={setPicked} />
      <C63 title="Section 63" onPick={setPicked} />
      <C67 title="Section 67" onPick={setPicked} />
    </main>
  );
}
