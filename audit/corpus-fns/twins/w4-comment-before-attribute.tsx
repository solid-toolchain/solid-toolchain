// Project host only (W4, #202): solid-devtools packages/frontend/src/dgraph.tsx:142 (ledger TRUE)
// and structure.tsx:925/926 (TRUE-P). The compile host reports them; `solid-check` leaves the
// whole module to the marker-blind rules because a comment sits right before an attribute's
// expression (`highlighted={ // … }`), which the build's `staticMarker` could equal only if the
// project configured that exact text. Nothing attests the marker (no solid-check.json, the Vite
// config not read whole).
import { createSignal, For } from "solid-js";

const GraphNode = (props: { node: { name: string }; highlighted: boolean }) => {
  const { name } = props.node;
  return <div class={props.highlighted ? "on" : "off"}>{name}</div>;
};

export function View() {
  const [graph, setGraph] = createSignal<Record<string, { name: string }>>({ a: { name: "x" } });
  const [hover] = createSignal(false);
  return (
    <div onClick={() => setGraph({ a: { name: "y" } })}>
      <For each={["a"]}>
        {(id) => (
          <GraphNode
            node={graph()[id]!}
            highlighted={
              // hovered node should take precedence over inspected node
              hover()
            }
          />
        )}
      </For>
    </div>
  );
}
