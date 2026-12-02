//! eslint-plugin-solid 0.20.1's `no-unused-signal` suites (MIT), ported verbatim:
//! `test/rules/no-unused-signal.test.ts` and `.imports.test.ts`. Each invalid case: its code and
//! the suggestion's output, when the plugin offers one.

pub const VALID: &[&str] = &[
    r#"import { createSignal } from "solid-js";
const [count, setCount] = createSignal(0);
console.log(count());
setCount(1);"#,
    r#"import { createSignal } from "solid-js";
function Counter() {
  const [count, setCount] = createSignal(0);
  return <Child value={count} onIncrement={setCount} />;
}"#,
    r#"import { createSignal } from "solid-js";
export const [theme, setTheme] = createSignal("light");"#,
    r#"import { createSignal } from "solid-js";
const tuple = createSignal(0);
use(tuple);"#,
    r#"import { createSignal } from "my-solid-renderer";
const [count, setCount] = createSignal(0);
console.log(count());"#,
    r#"import { createStore } from "solid-js";
const [store, setStore] = createStore({ n: 0 });
console.log(store.n);
setStore((draft) => draft.n++);"#,
    r#"import { createOptimistic } from "solid-js";
const [likes, setLikes] = createOptimistic(0);
console.log(likes());
setLikes(1);"#,
    r#"import { createStore } from "solid-js";
const [data] = createStore(() => api.load(), { items: [] });
console.log(data.items.length);"#,
    r#"import { createSignal } from "solid-js";
const [count, setCount] = createSignal(0);
const [doubled] = createSignal(() => count() * 2);
console.log(doubled());
setCount(1);"#,
    r#"import { createSignal } from "solid-js";
const compute = () => 2;
const [doubled] = createSignal(compute);
console.log(doubled());"#,
    r#"import { createSignal } from "solid-js";
function compute() { return 2; }
const [doubled] = createSignal(compute);
console.log(doubled());"#,
    r#"const createSignal = (v) => [() => v, () => {}];
const [count, setCount] = createSignal(0);
console.log(count());"#,
    r#"import { createSignal } from "another-library";
const [count, setCount] = createSignal(0);
console.log(count());"#,
];

/// `(code, suggestion output, needs the plugin's `moduleSources` setting)`.
pub const INVALID: &[(&str, Option<&str>, bool)] = &[
    (
        r#"import { createSignal } from "solid-js";
const [count, setCount] = createSignal(0);
console.log(count());"#,
        Some(
            r#"import { createSignal } from "solid-js";
const count = () => 0;
console.log(count());"#,
        ),
        false,
    ),
    (
        r#"import { createSignal } from "solid-js";
const [count] = createSignal(0);
console.log(count());"#,
        Some(
            r#"import { createSignal } from "solid-js";
const count = () => 0;
console.log(count());"#,
        ),
        false,
    ),
    (
        r#"import { createSignal } from "solid-js";
const [items, setItems] = createSignal([]);
console.log(items());"#,
        None,
        false,
    ),
    (
        r#"import { createSignal } from "solid-js";
const [count, setCount] = createSignal(0);
setCount(5);"#,
        None,
        false,
    ),
    (
        r#"import { createSignal } from "solid-js";
const [, setCount] = createSignal(0);
setCount(5);"#,
        None,
        false,
    ),
    (
        r#"import { createStore } from "solid-js";
const [config] = createStore({ theme: "dark" });
console.log(config.theme);"#,
        None,
        false,
    ),
    (
        r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ n: 0 });
setState((draft) => draft.n++);"#,
        None,
        false,
    ),
    (
        r#"import { createOptimistic } from "solid-js";
const [likes, setLikes] = createOptimistic(0);
console.log(likes());"#,
        None,
        false,
    ),
    (
        r#"import { createSignal } from "solid-js";
export function Exported() {
  const [unused] = createSignal(0);
  return <p>{unused()}</p>;
}"#,
        Some(
            r#"import { createSignal } from "solid-js";
export function Exported() {
  const unused = () => 0;
  return <p>{unused()}</p>;
}"#,
        ),
        false,
    ),
    (
        r#"import { createStore } from "solid-js";
const [data] = createStore(() => api.load(), { items: [] });"#,
        None,
        false,
    ),
    (
        r#"import { createSignal } from "solid-js";
const [count] = createSignal(someValue);
console.log(count());"#,
        None,
        true,
    ),
    (
        r#"import { createSignal } from "my-solid-renderer";
const [count, setCount] = createSignal(0);
console.log(count());"#,
        Some(
            r#"import { createSignal } from "my-solid-renderer";
const count = () => 0;
console.log(count());"#,
        ),
        true,
    ),
    (
        r#"import { createSignal as signal } from "solid-js";
const [count, setCount] = signal(0);
setCount(5);"#,
        None,
        false,
    ),
];
