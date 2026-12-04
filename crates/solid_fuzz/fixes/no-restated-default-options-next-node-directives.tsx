import { createEffect, createMemo, createSignal } from "solid-js";

// Each directive applies to the option after it: removing that option would hand it to the
// next one (#60). Rome's, Stylelint's, JetBrains', Flow's and Deno's coverage directives.
export const [count, setCount] = createSignal(0, {
  // rome-ignore lint: kept as written
  ownedWrite: false,
  name: "count",
});

export const double = createMemo(() => count() * 2, {
  // stylelint-disable-next-line
  lazy: false,
  name: "double",
});

export const triple = createMemo(() => count() * 3, {
  // noinspection JSUnusedGlobalSymbols
  lazy: false,
  name: "triple",
});

export const quadruple = createMemo(() => count() * 4, {
  // $FlowFixMe
  lazy: false,
  name: "quadruple",
});

createEffect(
  () => count(),
  () => {},
  {
    // deno-coverage-ignore
    defer: false,
    name: "log",
  },
);
