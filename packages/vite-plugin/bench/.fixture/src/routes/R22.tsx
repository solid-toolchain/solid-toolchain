import { createSignal } from 'solid-js';
import C374 from '../components/C374';
import C378 from '../components/C378';
import C382 from '../components/C382';
import C386 from '../components/C386';
import C390 from '../components/C390';

export default function R22() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r22">
      <h1>Route 22</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C374 title="Section 374" onPick={setPicked} />
      <C378 title="Section 378" onPick={setPicked} />
      <C382 title="Section 382" onPick={setPicked} />
      <C386 title="Section 386" onPick={setPicked} />
      <C390 title="Section 390" onPick={setPicked} />
    </main>
  );
}
