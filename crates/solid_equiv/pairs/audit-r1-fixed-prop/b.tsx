// R1: a module-local component whose every render site passes a value fixed for the
// instance's life: a <For> row's item, a keyed <Show>'s value, a member of the parent's own
// snapshot of JSON data nothing writes. SerovalViewer.tsx's TreeValue (reactivity x15,
// components-return-once x23), icons.tsx (no-destructure x22).
import { For, Show, createSignal } from "solid-js";
type Node = { t: number; label: string; next?: Node };
const [rows, setRows] = createSignal<Node[]>(JSON.parse('[{"t":1,"label":"a"},{"t":2,"label":"b","next":{"t":1,"label":"c"}}]'));
function preview(node: Node) {
  return `${node.t}:${node.label}`;
}
function Row(props: { node: Node }) {
  return (
    <>
      {props.node.t === 1 ? (
        <b title={preview(props.node)}>{props.node.label}</b>
      ) : (
        <i title={preview(props.node)}>
          {props.node.label}
          <Show when={props.node.next} keyed>{(n) => <Row node={n} />}</Show>
          {props.node.next && <Row node={props.node.next} />}
        </i>
      )}
    </>
  );
}
function Icon(props: { id: string }) {
  return <svg id={`icon_${props.id}`} />;
}
const ICONS = { a: Icon, b: Icon } as const;
export function List() {
  return (
    <ul>
      <For each={rows()}>{(r) => <li><Row node={r} /></li>}</For>
      {(Object.keys(ICONS) as (keyof typeof ICONS)[]).map((name) => {
        const C = ICONS[name];
        return <C id={name} />;
      })}
      <button onClick={() => setRows([...rows()].reverse())}>reverse</button>
    </ul>
  );
}
