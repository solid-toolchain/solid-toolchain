// A: onCleanup inside a component that inlines into its host (host mounted under a toggled <Show>).
import { onCleanup, createSignal, Show } from 'solid-js';
import { log } from './log';
function Child(props: { label: string }) {
  log('A child body');
  onCleanup(() => log('A child cleanup'));
  return <span class="a-child">{props.label}</span>;
}
function Host() {
  log('A host body');
  onCleanup(() => log('A host cleanup'));
  return <div class="a-host"><Child label="a1" /><Child label="a2" /></div>;
}
export function CaseA() {
  const [on, setOn] = createSignal(true);
  return <section id="A"><button id="A-toggle" onClick={() => setOn((v) => !v)}>toggle A</button><Show when={on()}><Host /></Show></section>;
}
