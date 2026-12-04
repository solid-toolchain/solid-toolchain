import { createMemo } from "solid-js";

// `deno fmt` leaves the next item as written: removing `lazy: false` would hand the
// directive to `name` (#60).
export const label = createMemo(() => "a", {
  // deno-fmt-ignore
  lazy: false,
  name: "label",
});

// The control: the directive applies to `name`, which stays; `lazy` after it may go.
export const kept = createMemo(() => "b", {
  // deno-fmt-ignore
  name: "kept",
  lazy: false,
});
