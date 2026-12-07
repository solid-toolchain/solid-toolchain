import { createSignal } from "solid-js";

// #345: code the module runs dispatches an event to a listener before the first render settles,
// so the listener's write commits at the first flush, after the component's run read the value
// (writes are staged): a fix that moves the condition into JSX would change what that render
// settles to (`<i>yes</i>` where the early return keeps `<b>no</b>`). Reported, with no fix.

// A ref callback clicks its own element.
export function RefClick() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return (
    <b ref={(el) => el.click()} onClick={() => setS(true)}>
      no
    </b>
  );
}

// A microtask clicks the element.
export function MicrotaskClick() {
  const [s, setS] = createSignal(false);
  let el!: HTMLElement;
  queueMicrotask(() => el.click());
  if (s()) return <i>yes</i>;
  return (
    <b ref={el} onClick={() => setS(true)}>
      no
    </b>
  );
}

// A ref callback dispatches an event.
export function RefDispatch() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return (
    <b
      ref={(el) => el.dispatchEvent(new MouseEvent("click", { bubbles: true }))}
      onClick={() => setS(true)}
    >
      no
    </b>
  );
}

// A ref callback focuses its own element (`focus` runs the listener at once).
export function RefFocus() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return (
    <input
      ref={(el) => queueMicrotask(() => el.focus())}
      onFocus={() => setS(true)}
      value="no"
    />
  );
}
