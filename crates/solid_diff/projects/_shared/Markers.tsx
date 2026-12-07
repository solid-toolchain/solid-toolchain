import { createSignal } from "solid-js";

// A comment where Solid reads a static marker: what it means is the build's `staticMarker`.
export function Marked(props: { title: string; label: string }) {
  const [count, setCount] = createSignal(0);
  return (
    <div title={/*@once*/ props.title} onClick={() => setCount(count() + 1)}>
      {/* note */ count()}
      <span className="label">{/*@static*/ props.label}</span>
      <i></i>
    </div>
  );
}
