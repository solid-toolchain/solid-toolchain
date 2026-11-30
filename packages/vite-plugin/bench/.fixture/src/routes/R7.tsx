import { createSignal } from 'solid-js';
import C119 from '../components/C119';
import C123 from '../components/C123';
import C127 from '../components/C127';
import C131 from '../components/C131';
import C135 from '../components/C135';

export default function R7() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r7">
      <h1>Route 7</h1>
      <p>Picked: {picked() ?? 'none'}</p>
      <C119 title="Section 119" onPick={setPicked} />
      <C123 title="Section 123" onPick={setPicked} />
      <C127 title="Section 127" onPick={setPicked} />
      <C131 title="Section 131" onPick={setPicked} />
      <C135 title="Section 135" onPick={setPicked} />
    </main>
  );
}
