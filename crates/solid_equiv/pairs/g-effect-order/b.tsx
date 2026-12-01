// Repro G as solid-optimizer inlines `Inlined`: both bodies hoisted to the top of the host, so
// they (and their effects) run before the first `NotInlined`.
import { createEffect, createRenderEffect } from "solid-js";
import { log } from "solid-equiv";
function NotInlined({ id }: { id: string }) {
  log("G body " + id);
  createRenderEffect(() => id, v => log("G render effect " + v));
  createEffect(() => id, v => log("G effect " + v));
  return <b>{id}</b>;
}
export function CaseG() {
  log("G host body");
  log("G body i1");
  createRenderEffect(() => "i1", v => log("G render effect " + v));
  createEffect(() => "i1", v => log("G effect " + v));
  log("G body i2");
  createRenderEffect(() => "i2", v => log("G render effect " + v));
  createEffect(() => "i2", v => log("G effect " + v));
  return (
    <section id="G">
      <NotInlined id="n1" />
      <i>{"i1"}</i>
      <span ref={() => log("G ref span")} />
      <NotInlined id="n2" />
      <i>{"i2"}</i>
    </section>
  );
}
