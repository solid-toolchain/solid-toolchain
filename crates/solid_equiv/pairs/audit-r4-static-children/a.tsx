// AUDIT R4 (tanstack start examples' __root.tsx `RootDocument`/`RootLayout` x10): a module-local
// component whose every render site passes static JSX children (`<Outlet />`,
// `<DefaultCatchBoundary {...props} />`). The children getter only creates components, which
// Solid runs untracked, so the destructured `children` holds what `props.children` reads, after
// any update too. A: destructured (the corpus); B: `props.children`.
import { createSignal, type JSX } from "solid-js";
const [n, setN] = createSignal(0);
function Outlet() {
  console.log("outlet body");
  return <span>outlet {n()}</span>;
}
function Boundary(props: { error: string; reset: () => void }) {
  return <i onClick={props.reset}>{props.error} {n()}</i>;
}
function Doc({ children }: { children: JSX.Element }) {
  return (
    <main>
      <h1>doc {n()}</h1>
      {children}
      <button onClick={() => setN(n() + 1)}>next</button>
    </main>
  );
}
function Fallback(props: { error: string; reset: () => void }) {
  return (
    <Doc>
      <Boundary {...props} />
    </Doc>
  );
}
export function App() {
  const [error, setError] = createSignal("boom");
  return (
    <div>
      <Doc>
        <Outlet />
      </Doc>
      <Fallback error={error()} reset={() => setError("again")} />
    </div>
  );
}
