import { createSignal } from 'solid-js';
import C221 from '../components/C221';
import C225 from '../components/C225';
import C229 from '../components/C229';
import C233 from '../components/C233';
import C237 from '../components/C237';

export default function R13() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r13">
      <h1>Route 13</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C221 title="Section 221" onPick={setPicked} />
      <C225 title="Section 225" onPick={setPicked} />
      <C229 title="Section 229" onPick={setPicked} />
      <C233 title="Section 233" onPick={setPicked} />
      <C237 title="Section 237" onPick={setPicked} />
    </main>
  );
}
