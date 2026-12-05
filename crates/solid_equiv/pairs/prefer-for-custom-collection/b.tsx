// `solid/prefer-for`'s premise (#171): a value typed `string[]` where TypeScript never checked
// it (JSDoc in unchecked JavaScript, a `.d.ts`, a `declare`) may be a custom collection with its
// own `.map`. `.map` renders its rows; `<For>` over it (B) renders nothing.
import { For, createSignal } from "solid-js";
const rows: string[] = { map: (render: (row: string) => unknown) => [render("custom")] } as any;
export function List() {
  const [tick, setTick] = createSignal(0);
  return (
    <ul>
      <button onClick={() => setTick(tick() + 1)}>next</button>
      <For each={rows}>{(row) => <li>{row} {tick()}</li>}</For>
    </ul>
  );
}
