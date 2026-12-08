// Audit (corpus FP): tanstack solid-start-client Hydrate.tsx. `props.when._h(props)` calls a
// component function directly (withHydrationRenderer(strategy, GenericHydrate)): in the
// original it runs untracked in Hydrate's body; components-return-once's fragment fix moves it
// into the fragment's tracked computation, so a signal its body reads re-runs the whole body.
import { strategy, Toggle } from "./gen";
function Hydrate(props: { when: any; prefetch?: any; label: string }) {
  if (typeof props.when === "function" || typeof props.prefetch === "function") {
    return <b>dynamic</b>;
  }
  return props.when._h(props);
}
export function App() {
  return (
    <div>
      <Hydrate when={strategy} label="x" />
      <Toggle />
    </div>
  );
}
