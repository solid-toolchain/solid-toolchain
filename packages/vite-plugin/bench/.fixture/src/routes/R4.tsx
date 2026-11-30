import { createSignal } from 'solid-js';
import C68 from '../components/C68';
import C72 from '../components/C72';
import C76 from '../components/C76';
import C80 from '../components/C80';
import C84 from '../components/C84';

export default function R4() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r4">
      <h1>Route 4</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C68 title="Section 68" onPick={setPicked} />
      <C72 title="Section 72" onPick={setPicked} />
      <C76 title="Section 76" onPick={setPicked} />
      <C80 title="Section 80" onPick={setPicked} />
      <C84 title="Section 84" onPick={setPicked} />
    </main>
  );
}
