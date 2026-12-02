//! eslint-plugin-solid 0.20.1's `no-write-in-pure-computation` suites (MIT), ported verbatim:
//! `test/rules/no-write-in-pure-computation.test.ts` and `.imports.test.ts`.

pub const VALID: &[&str] = &[
    r#"import { createSignal, createEffect } from "solid-js";
const [count, setCount] = createSignal(0);
const [double, setDouble] = createSignal(0);
createEffect(() => count(), (value) => setDouble(value * 2));"#,
    r#"import { createSignal, createMemo } from "solid-js";
const [count, setCount] = createSignal(0);
const handler = createMemo(() => () => setCount(count() + 1));"#,
    r#"import { createSignal } from "solid-js";
const [count, setCount] = createSignal(0);
setCount(5);"#,
    r#"import { createSignal, createMemo } from "solid-js";
const [count, setCount] = createSignal(0);
const double = createMemo(() => count() * 2);"#,
    r#"import { createMemo } from "solid-js";
const result = createMemo(() => transform(input()));"#,
    r#"ownedWrite: true"#,
    r#"import { createSignal, createMemo } from "solid-js";
const [cache, setCache] = createSignal(0, { ownedWrite: true });
const value = createMemo(() => {
  setCache(compute());
  return cache();
});"#,
    r#"import { createSignal, createEffect } from "solid-js";
const [last, setLast] = createSignal("", { name: "last", ownedWrite: true });
createEffect(() => {
  setLast(query());
  return query();
}, (value) => console.log(value));"#,
    r#"import { createSignal, createMemo } from "solid-js";
const opts = { ownedWrite: true };
const [cache, setCache] = createSignal(0, opts);
const value = createMemo(() => {
  setCache(compute());
  return cache();
});"#,
    r#"import { createSignal, createMemo } from "solid-js";
const [cache, setCache] = createSignal(0, signalOptions);
const value = createMemo(() => {
  setCache(compute());
  return cache();
});"#,
    r#"import { createSignal, createMemo } from "solid-js";
const opts = { name: "cache" };
opts.ownedWrite = true;
const [cache, setCache] = createSignal(0, opts);
const value = createMemo(() => {
  setCache(compute());
  return cache();
});"#,
    r#"import { createSignal, createMemo } from "solid-js";
const [cache, setCache] = createSignal(0, { ...baseOptions });
const value = createMemo(() => {
  setCache(compute());
  return cache();
});"#,
    r#"import { createSignal, onSettled, createTrackedEffect } from "solid-js";
function Counter() {
  const [count, setCount] = createSignal(0);
  onSettled(() => setCount(1));
  createTrackedEffect(() => setCount(count() + 1));
  const onClick = () => setCount(count() + 1);
  return <button onClick={onClick}>{count()}</button>;
}"#,
    r#"import { createSignal, createEffect } from "solid-js";
function Tracker() {
  const [pos, setPos] = createSignal(0);
  const [log, setLog] = createSignal("");
  createEffect(() => pos(), (value) => setLog(String(value)));
  return <div>{log()}</div>;
}"#,
    r#"import { createSignal } from "solid-js";
const [flag, setFlag] = createSignal(false);
function renderReset() {
  setFlag(false);
  return <div />;
}"#,
    r#"import { createSignal } from "solid-js";
const [n, setN] = createSignal(0);
const rows = items.map((item) => {
  setN(item.id);
  return <li>{item.name}</li>;
});"#,
    r#"import { createSignal } from "solid-js";
function Widget() {
  const [cache, setCache] = createSignal(0, { ownedWrite: true });
  setCache(1);
  return <div>{cache()}</div>;
}"#,
    r#"import { createSignal } from "solid-js";
function useCounter() {
  const [count, setCount] = createSignal(0);
  setCount(1);
  return count;
}"#,
];

pub const INVALID: &[&str] = &[
    r#"import { createSignal, createDeferred } from "solid-js";
const [count, setCount] = createSignal(0);
const bad = createDeferred(() => {
  setCount(count() + 1);
  return count();
});"#,
    r#"import { createSignal, createMemo } from "solid-js";
const [count, setCount] = createSignal(0);
const bad = createMemo(() => {
  setCount(count() + 1);
  return count();
});"#,
    r#"import { createSignal, createEffect } from "solid-js";
const [log, setLog] = createSignal("");
createEffect(() => {
  setLog(query());
  return query();
}, (value) => console.log(value));"#,
    r#"import { createSignal, createRenderEffect } from "solid-js";
const [size, setSize] = createSignal(0);
createRenderEffect(() => {
  setSize(width());
  return width();
}, (value) => update(value));"#,
    r#"import { createStore, createMemo } from "solid-js";
const [store, setStore] = createStore({ count: 0 });
const bad = createMemo(() => {
  setStore((draft) => draft.count++);
  return store.count;
});"#,
    r#"import { createSignal, createMemo } from "solid-js";
const [count, setCount] = createSignal(0, { name: "count" });
const bad = createMemo(() => {
  setCount(count() + 1);
  return count();
});"#,
    r#"import { createSignal, createMemo } from "solid-js";
const opts = { name: "count" };
const [count, setCount] = createSignal(0, opts);
const bad = createMemo(() => {
  setCount(count() + 1);
  return count();
});"#,
    r#"import { createSignal, createMemo } from "solid-js";
const [count, setCount] = createSignal(0, { ownedWrite: false });
const bad = createMemo(() => {
  setCount(count() + 1);
  return count();
});"#,
    r#"import { createStore, createMemo } from "solid-js";
const [store, setStore] = createStore({ count: 0 }, { ownedWrite: true });
const bad = createMemo(() => {
  setStore((draft) => draft.count++);
  return store.count;
});"#,
    r#"import { createSignal } from "solid-js";
function Counter() {
  const [count, setCount] = createSignal(0);
  setCount(1);
  return <div>{count()}</div>;
}"#,
    r#"import { createSignal } from "solid-js";
const [theme, setTheme] = createSignal("dark");
const Header = () => {
  setTheme("light");
  return <header>{theme()}</header>;
};"#,
    r#"import { createSignal, createStore } from "solid-js";
function App(props) {
  const [store, setStore] = createStore({ ready: false });
  if (props.eager) setStore((draft) => { draft.ready = true; });
  return <div>{String(store.ready)}</div>;
}"#,
];

pub const IMPORTS_VALID: &[&str] = &[r#"import { createSignal } from "solid-js";
import { createMemo } from "another-library";
const [count, setCount] = createSignal(0);
const bad = createMemo(() => setCount(1));"#];

pub const IMPORTS_INVALID: &[&str] = &[
    r#"import { createSignal as signal, createMemo as memo } from "solid-js";
const [count, setCount] = signal(0);
const bad = memo(() => {
  setCount(count() + 1);
  return count();
});"#,
];
