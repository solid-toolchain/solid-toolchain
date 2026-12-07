import { createSignal } from "solid-js";

// A library package: no Vite config of its own; the apps that import it compile it.
export function Badge(props: { label: string }) {
  const [hot, setHot] = createSignal(false);
  return (
    <span class={"badge " + (hot() ? "hot" : "")} onMouseEnter={() => setHot(true)}>
      {/* note */ props.label}
    </span>
  );
}
