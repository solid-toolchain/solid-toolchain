import { createSignal } from 'solid-js';
import C187 from '../components/C187';
import C191 from '../components/C191';
import C195 from '../components/C195';
import C199 from '../components/C199';
import C203 from '../components/C203';

export default function R11() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r11">
      <h1>Route 11</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C187 title="Section 187" onPick={setPicked} />
      <C191 title="Section 191" onPick={setPicked} />
      <C195 title="Section 195" onPick={setPicked} />
      <C199 title="Section 199" onPick={setPicked} />
      <C203 title="Section 203" onPick={setPicked} />
    </main>
  );
}
