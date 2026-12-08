// The twin without the comment: `solid-check` reports no-destructure at `const { name } = props.node`.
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
      <For each={["a"]}>{(id) => <GraphNode node={graph()[id]!} highlighted={hover()} />}</For>
    </div>
  );
}
