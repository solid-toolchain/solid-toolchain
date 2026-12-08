// AUDIT R3 (tanstack server-functions function-method/index.tsx `Test`): a module-local component
// rendered only as `<Test {...testCase} />` over `Object.entries` of a module `const` object
// literal nothing writes. Solid 2.0.4's default `<For>` hands the row its raw item, so each prop
// is a member of that literal, fixed for the row's life. A: destructured (the corpus); B: `props`.
import { For, createSignal } from "solid-js";
const functions = {
  first: { fn: () => "one", expected: { name: "first" } },
  second: { fn: () => "two", expected: { name: "second" } },
};
function Test(props: { fn: () => string; expected: { name: string } }) {
  const [result, setResult] = createSignal<string | null>(null);
  return (
    <div data-name={props.expected.name}>
      {JSON.stringify(props.expected)} {result() ?? "Loading"}
      <button onClick={() => setResult(props.fn())}>run {props.expected.name}</button>
    </div>
  );
}
export function App() {
  const [tick, setTick] = createSignal(0);
  return (
    <div>
      <For each={Object.entries(functions)}>{([, testCase]) => <Test {...testCase} />}</For>
      <button onClick={() => setTick(tick() + 1)}>tick {tick()}</button>
    </div>
  );
}
