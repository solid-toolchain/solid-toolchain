import { createSignal } from "solid-js";

// #345: events the browser fires on its own, with no user and no code of the module: a
// listener for one may run before the first render settles, so its write may commit at the
// first flush. Reported, with no fix.

// An iframe's `load` (about:blank loads as the iframe is inserted).
export function FrameLoad() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return <iframe onLoad={() => setS(true)} />;
}

// An image's `error` (a URL that fails).
export function ImageError() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return <img src="data:," onError={() => setS(true)} />;
}

// `autofocus` and a `focus` listener.
export function AutoFocus() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return <input autofocus onFocus={() => setS(true)} />;
}

// An open `<details>`' `toggle`.
export function DetailsToggle() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return (
    <details open onToggle={() => setS(true)}>
      no
    </details>
  );
}
