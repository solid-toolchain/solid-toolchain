// Review of #384: a member read of a module-local object whose getter calls a component.
// In the original the getter runs once, untracked, in Hydrate's body; components-return-once's
// fragment fix (b) moves the read into the fragment's tracked computation, so the signal the
// component's body reads re-runs the getter and the component.
import { Generic, Toggle } from "./gen";
const view = {
  get el() {
    return Generic({ label: "x" });
  },
};
export function Hydrate(props: { on: boolean }) {
  if (props.on) return view.el;
  return <b>off</b>;
}
export function App() {
  return (
    <div>
      <Hydrate on={true} />
      <Toggle />
    </div>
  );
}
