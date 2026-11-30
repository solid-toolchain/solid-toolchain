import { createSignal } from 'solid-js';
import C85 from '../components/C85';
import C89 from '../components/C89';
import C93 from '../components/C93';
import C97 from '../components/C97';
import C101 from '../components/C101';

export default function R5() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r5">
      <h1>Route 5</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C85 title="Section 85" onPick={setPicked} />
      <C89 title="Section 89" onPick={setPicked} />
      <C93 title="Section 93" onPick={setPicked} />
      <C97 title="Section 97" onPick={setPicked} />
      <C101 title="Section 101" onPick={setPicked} />
    </main>
  );
}
