// Repro G: effect registration order between siblings, as written.
import { createEffect, createRenderEffect } from "solid-js";
import { log } from "solid-equiv";
function Inlined(props: { id: string }) {
  log("G body " + props.id);
  createRenderEffect(() => props.id, v => log("G render effect " + v));
  createEffect(() => props.id, v => log("G effect " + v));
  return <i>{props.id}</i>;
}
function NotInlined({ id }: { id: string }) {
  log("G body " + id);
  createRenderEffect(() => id, v => log("G render effect " + v));
  createEffect(() => id, v => log("G effect " + v));
  return <b>{id}</b>;
}
export function CaseG() {
  log("G host body");
  return (
    <section id="G">
      <NotInlined id="n1" />
      <Inlined id="i1" />
      <span ref={() => log("G ref span")} />
      <NotInlined id="n2" />
      <Inlined id="i2" />
    </section>
  );
}
