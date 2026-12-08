// FN audit (prefer-for, shape PF-1): solid-primitives orientation.stories.tsx:198. A list
// signal seeded with `[]` whose only write is an updater returning `[...].slice()`, so every
// value is a fresh dense array; the list re-runs on every write and `.map` remakes every row
// (each row's `ref` runs again), where `<For>` keeps the rows of the items that stay. The
// harness clicks each button once: the second click remakes row t1 under `.map` only.
import { For, createSignal } from "solid-js";
type Entry = { time: string; angle: number };
export function Log() {
  const [log, setLog] = createSignal<Entry[]>([]);
  let n = 0;
  const rotate = () => {
    n++;
    setLog((prev) => [{ time: `t${n}`, angle: n * 90 }, ...prev].slice(0, 6));
  };
  return (
    <div>
      <button onClick={rotate}>rotate</button>
      <button onClick={rotate}>rotate again</button>
      {log().length === 0 ? (
        <span>No events yet</span>
      ) : (
        <For each={log()}>{(entry) => (
          <div ref={() => console.log("row made", entry.time)}>
            <span>{entry.time}</span> <strong>{entry.angle}°</strong>
          </div>
        )}</For>
      )}
    </div>
  );
}
