import { createSignal } from 'solid-js';
import C238 from '../components/C238';
import C242 from '../components/C242';
import C246 from '../components/C246';
import C250 from '../components/C250';
import C254 from '../components/C254';

export default function R14() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r14">
      <h1>Route 14</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C238 title="Section 238" onPick={setPicked} />
      <C242 title="Section 242" onPick={setPicked} />
      <C246 title="Section 246" onPick={setPicked} />
      <C250 title="Section 250" onPick={setPicked} />
      <C254 title="Section 254" onPick={setPicked} />
    </main>
  );
}
