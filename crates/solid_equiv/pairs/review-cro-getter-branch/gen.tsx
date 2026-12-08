import { createSignal } from "solid-js";
const [hydrated, setHydrated] = createSignal(false);
export function Generic(props: { label: string }) {
  const initial = hydrated();
  console.log("generic body", initial);
  return <span>{props.label}:{String(initial)}</span>;
}
export const strategy = { _h: (props: any) => Generic(props) };
export function Toggle() {
  return <button onClick={() => setHydrated(true)}>hydrate</button>;
}
