import { createSignal } from 'solid-js';
import C153 from '../components/C153';
import C157 from '../components/C157';
import C161 from '../components/C161';
import C165 from '../components/C165';
import C169 from '../components/C169';

export default function R9() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r9">
      <h1>Route 9</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C153 title="Section 153" onPick={setPicked} />
      <C157 title="Section 157" onPick={setPicked} />
      <C161 title="Section 161" onPick={setPicked} />
      <C165 title="Section 165" onPick={setPicked} />
      <C169 title="Section 169" onPick={setPicked} />
    </main>
  );
}
