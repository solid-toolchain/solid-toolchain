// #362: a bound handler on an event that is not delegated becomes
// `el.addEventListener("change", e => handler(data, e))`, reading the handler and its data in
// the listener, so the listener's parameter is named fresh when the module spells `e`
// (`e2 => handler(e, e2)`). Upstream 2.0.3 always binds `e`, which shadows the user's `e`: the
// handler gets the event as its data, or is read from the event.
declare function log(...values: any[]): void;
const handler = (data: any, event: any) =>
  log("change", typeof data === "string" ? data : "not the data", event.type);
export function Data() {
  const e = "the data";
  return <input onChange={[handler, e]} onMouseEnter={[handler, e]} />;
}
export function Handler() {
  const e = { handler };
  return <input onChange={[e.handler, "fixed"]} />;
}
