import { createSignal } from 'solid-js';
import C289 from '../components/C289';
import C293 from '../components/C293';
import C297 from '../components/C297';
import C301 from '../components/C301';
import C305 from '../components/C305';

export default function R17() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r17">
      <h1>Route 17</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C289 title="Section 289" onPick={setPicked} />
      <C293 title="Section 293" onPick={setPicked} />
      <C297 title="Section 297" onPick={setPicked} />
      <C301 title="Section 301" onPick={setPicked} />
      <C305 title="Section 305" onPick={setPicked} />
    </main>
  );
}
