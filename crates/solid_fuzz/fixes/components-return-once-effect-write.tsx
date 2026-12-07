import {
  createEffect,
  createMemo,
  createRenderEffect,
  createSignal,
  onSettled,
} from "solid-js";

// #343: a write that runs before the first render settles commits at the first flush, after the
// component's run read the value (writes are staged), so a fix that moves the condition into
// JSX would change what that render settles to (`<i>yes</i>` where the early return keeps
// `<b>no</b>`). Reported, with no fix, in each role that runs then.

// An effect's effect half.
export function EffectHalf() {
  const [s, setS] = createSignal(false);
  createEffect(
    () => 1,
    () => {
      setS(true);
    },
  );
  if (s()) return <i>yes</i>;
  return <b>no</b>;
}

// The same, a final conditional.
export function EffectHalfFinal() {
  const [s, setS] = createSignal(false);
  createEffect(
    () => 1,
    () => {
      setS(true);
    },
  );
  return s() ? <i>yes</i> : <b>no</b>;
}

// A render effect's apply half.
export function RenderApply() {
  const [s, setS] = createSignal(false);
  createRenderEffect(
    () => 1,
    () => {
      setS(true);
    },
  );
  if (s()) return <i>yes</i>;
  return <b>no</b>;
}

// An effect's compute half.
export function ComputeWrite() {
  const [s, setS] = createSignal(false);
  createEffect(
    () => {
      setS(true);
      return 1;
    },
    () => {},
  );
  if (s()) return <i>yes</i>;
  return <b>no</b>;
}

// A memo's compute function.
export function MemoWrite() {
  const [s, setS] = createSignal(false);
  const m = createMemo(() => {
    setS(true);
    return 1;
  });
  m();
  if (s()) return <i>yes</i>;
  return <b>no</b>;
}

// `onSettled`.
export function Settled() {
  const [s, setS] = createSignal(false);
  onSettled(() => {
    setS(true);
  });
  if (s()) return <i>yes</i>;
  return <b>no</b>;
}

// The component's own run, before the guard.
export function BodyWrite() {
  const [s, setS] = createSignal(false);
  setS(true);
  if (s()) return <i>yes</i>;
  return <b>no</b>;
}

// A ref callback.
export function RefWrite() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return <b ref={() => setS(true)}>no</b>;
}

// A function inserted as a native element's child (a render effect of its own).
export function InsertedWrite() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return (
    <b>
      no
      {() => {
        setS(true);
        return "";
      }}
    </b>
  );
}
