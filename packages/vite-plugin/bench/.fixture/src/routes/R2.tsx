import { createSignal } from 'solid-js';
import C34 from '../components/C34';
import C38 from '../components/C38';
import C42 from '../components/C42';
import C46 from '../components/C46';
import C50 from '../components/C50';

export default function R2() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r2">
      <h1>Route 2</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C34 title="Section 34" onPick={setPicked} />
      <C38 title="Section 38" onPick={setPicked} />
      <C42 title="Section 42" onPick={setPicked} />
      <C46 title="Section 46" onPick={setPicked} />
      <C50 title="Section 50" onPick={setPicked} />
    </main>
  );
}
