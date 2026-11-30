import { createSignal } from 'solid-js';
import C306 from '../components/C306';
import C310 from '../components/C310';
import C314 from '../components/C314';
import C318 from '../components/C318';
import C322 from '../components/C322';

export default function R18() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r18">
      <h1>Route 18</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C306 title="Section 306" onPick={setPicked} />
      <C310 title="Section 310" onPick={setPicked} />
      <C314 title="Section 314" onPick={setPicked} />
      <C318 title="Section 318" onPick={setPicked} />
      <C322 title="Section 322" onPick={setPicked} />
    </main>
  );
}
