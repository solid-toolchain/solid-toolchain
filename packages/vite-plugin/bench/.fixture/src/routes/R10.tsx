import { createSignal } from 'solid-js';
import C170 from '../components/C170';
import C174 from '../components/C174';
import C178 from '../components/C178';
import C182 from '../components/C182';
import C186 from '../components/C186';

export default function R10() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r10">
      <h1>Route 10</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C170 title="Section 170" onPick={setPicked} />
      <C174 title="Section 174" onPick={setPicked} />
      <C178 title="Section 178" onPick={setPicked} />
      <C182 title="Section 182" onPick={setPicked} />
      <C186 title="Section 186" onPick={setPicked} />
    </main>
  );
}
