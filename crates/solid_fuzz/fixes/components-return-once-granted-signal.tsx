// A type grant: a `createSignal<boolean>` written only booleans (a checkbox's `checked`, an
// updater's negation): the `<Show>` renders what `open() && …` does.
import { createSignal } from "solid-js";

export function Toggle() {
  const [open, setOpen] = createSignal<boolean>(false);
  return (
    open() && (
      <label>
        <input type="checkbox" onInput={(e) => setOpen(e.currentTarget.checked)} />
        <button onClick={() => setOpen((v) => !v)}>toggle</button>
      </label>
    )
  );
}
