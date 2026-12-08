// AUDIT R4's read-side limit: static component children (`<Outlet />`, whose getter tracks
// nothing) read where the compiler evaluates them again. Inside `<Show>`, each time it shows
// again `props.children` (B) runs the getter again and builds a new `<Outlet />`, whose body
// reads the signal anew; the destructured local (A) inserts the node it built first. So
// `solid/no-destructure` stays reported here: it is silent only for one read as a child of the
// native elements the body's top-level `return` gives (audit-r4-static-children).
import { createSignal, Show, type JSX } from "solid-js";
const [n, setN] = createSignal(0);
const [open, setOpen] = createSignal(true);
function Outlet() {
  const start = n();
  console.log("outlet body", start);
  return <span>outlet {start}</span>;
}
function Doc({ children }: { children: JSX.Element }) {
  return (
    <main>
      <button onClick={() => setOpen(false)}>hide</button>
      <button
        onClick={() => {
          setN(n() + 1);
          setOpen(true);
        }}
      >
        show
      </button>
      <Show when={open()}>{children}</Show>
    </main>
  );
}
export function App() {
  return (
    <Doc>
      <Outlet />
    </Doc>
  );
}
