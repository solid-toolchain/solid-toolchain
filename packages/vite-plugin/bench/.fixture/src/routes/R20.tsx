import { createSignal } from 'solid-js';
import C340 from '../components/C340';
import C344 from '../components/C344';
import C348 from '../components/C348';
import C352 from '../components/C352';
import C356 from '../components/C356';

export default function R20() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r20">
      <h1>Route 20</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C340 title="Section 340" onPick={setPicked} />
      <C344 title="Section 344" onPick={setPicked} />
      <C348 title="Section 348" onPick={setPicked} />
      <C352 title="Section 352" onPick={setPicked} />
      <C356 title="Section 356" onPick={setPicked} />
    </main>
  );
}
