// AUDIT R4 review (opus-r4): a component before the `{props.children}` insert (`<HeadContent />` in
// every R4 corpus site) runs before the static child with `props.children` (B), after it when
// destructured (A): order-sensitive state, here `createUniqueId`, swaps between them.
import { createUniqueId } from "solid-js";
function Head() {
  return <meta name={createUniqueId()} />;
}
function Outlet() {
  return <input id={createUniqueId()} />;
}
function Doc(props: any) {
  return (
    <main>
      <Head />
      <div>{props.children}</div>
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
