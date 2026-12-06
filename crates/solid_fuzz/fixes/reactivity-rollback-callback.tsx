// #241: a `solid/reactivity` fix on a custom element's attribute. Read where the compiler
// tracks it, the attribute updates when the source changes, and the element's
// `attributeChangedCallback` runs once more each time: the element's own state (here, a count
// of its calls) is no longer what it was. The rule withholds the fix (a custom element, a `ref`
// and `window` leave the module open: `CheckCx::update_reach`); the report stays.
import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
let calls = 0;
const tag = "review-rollback-callback";
if (!window.customElements.get(tag)) {
  window.customElements.define(tag, class extends window.HTMLElement {
    static observedAttributes = ["data-state"];
    attributeChangedCallback() { this.reviewCount?.(); }
  });
}
function attach(el) {
  el.reviewCount = () => { calls++; };
  // solid_equiv uses an inert document with no custom-element registry.
  if (!(el instanceof window.customElements.get(tag))) {
    const parent = el.parentNode;
    const next = el.nextSibling;
    window.document.adoptNode(el);
    window.customElements.upgrade(el);
    if (parent) parent.insertBefore(el, next);
  }
}
function Panel(props) {
  const state = props.state;
  return <div>
    <button onClick={() => setClosed(true)}>update</button>
    <review-rollback-callback ref={attach} data-state={state} />
    <button onClick={() => console.log("attributeChangedCallback calls", calls)}>read state</button>
  </div>;
}
export const App = () => <Panel state={closed() ? "closed" : "open"} />;
