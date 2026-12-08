// AUDIT R4 review (opus-r4): static component children (`<Outlet />`) destructured run the
// child component when the parameter is bound, before the parent's body; `props.children` runs
// it at its insert, after the body and the template code before it. Anything there the child
// observes (here a module binding the body writes) renders differently. A: destructured
// (silent on fix/r4-static-children 8675aa05a); B: `props.children`.
let current = "none";
function Outlet() {
  console.log("outlet sees", current);
  return <span>{current}</span>;
}
function Doc({ children }: any) {
  current = "doc";
  return <main>{children}</main>;
}
export function App() {
  return (
    <Doc>
      <Outlet />
    </Doc>
  );
}
