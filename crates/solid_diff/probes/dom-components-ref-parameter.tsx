// #362: a component's ref method binds a parameter (`ref(r$) {…}`) and reads the ref's
// expression inside it, so the parameter is named fresh when the module spells `r$`
// (`ref(r$2) { var _ref$ = o[r$]; … }`). Upstream 2.0.3 always binds `r$`, which shadows the
// user's `r$`: the ref reads `o[element]`, so the callable ref below is never called and the
// element is assigned to `o["[object HTMLDivElement]"]`. Callable, assignable and computed
// refs, several sharing one name, and a module binding `r$2` too (so `r$3`; the property
// `r$3` is no binding).
declare function log(...values: any[]): void;
function C(props: { ref?: any; children?: any }) {
  return <div ref={props.ref}>{props.children}</div>;
}
const o: Record<string, any> = { slot: (el: any) => log("slot ref", el.tagName) };
const fns: Record<string, (el: any) => void> = { a: (el) => log("fns.a ref", el.tagName) };
export function Assignable() {
  const r$ = "slot";
  return <C ref={o[r$]}>assignable</C>;
}
export function Several(props: { r$3?: string }) {
  const r$ = "slot";
  const r$2 = "second";
  return (
    <>
      <C ref={o[r$]}>first</C>
      <C ref={o[r$2]}>second</C>
      <C ref={o[props.r$3 ?? "third"]}>third</C>
      <C ref={fns[r$ === "slot" ? "a" : "b"]}>computed</C>
    </>
  );
}
