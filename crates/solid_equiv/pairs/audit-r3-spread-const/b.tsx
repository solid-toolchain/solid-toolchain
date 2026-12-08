// R3: every prop is a constant, through spreads of a const list's items. primitives/index.tsx.
import { For } from "solid-js";
const cases = [{ data: { type: "null" } }, { data: { type: "string" } }];
function Test(props: { method: string; data: { type: string } }) {

  return <div data-testid={`${props.method}-${props.data.type}`} />;
}
function Prim(props: { data: { type: string } }) {
  return <><Test {...props} method="post" /><Test {...props} method="get" /></>;
}
export function Route() {
  return <For each={cases}>{(t) => <Prim {...t} />}</For>;
}
