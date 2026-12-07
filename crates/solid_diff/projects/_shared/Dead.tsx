import { createSignal, Show } from "solid-js";

const DEBUG = false;

// Dead branches the facts prove never run.
export function Panel() {
  const [open, setOpen] = createSignal(false);
  if (DEBUG) {
    return <pre>{String(open())}</pre>;
  }
  return (
    <div onClick={() => setOpen(!open())}>
      <Show when={open()} keyed={false}>
        <p>open</p>
      </Show>
      {DEBUG && <a href="javascript:alert(1)">debug</a>}
    </div>
  );
}

// A comment that is not the build's marker (D1): the value stays behind its getter, so the link
// is built once `open()` turns true. Where any comment may be the marker, the value is read
// once (false) and the link is never built.
export function Menu() {
  const [open, setOpen] = createSignal(false);
  return (
    <nav onClick={() => setOpen(true)}>
      {/* note */ open() && <a href="javascript:void(0)">menu</a>}
    </nav>
  );
}
