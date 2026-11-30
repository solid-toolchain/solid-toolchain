import { createSignal } from 'solid-js';
import C323 from '../components/C323';
import C327 from '../components/C327';
import C331 from '../components/C331';
import C335 from '../components/C335';
import C339 from '../components/C339';

export default function R19() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r19">
      <h1>Route 19</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C323 title="Section 323" onPick={setPicked} />
      <C327 title="Section 327" onPick={setPicked} />
      <C331 title="Section 331" onPick={setPicked} />
      <C335 title="Section 335" onPick={setPicked} />
      <C339 title="Section 339" onPick={setPicked} />
    </main>
  );
}
