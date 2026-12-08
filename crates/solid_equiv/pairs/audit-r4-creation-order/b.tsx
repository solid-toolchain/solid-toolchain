// AUDIT R4 review (opus-r4): static component children (`<Outlet />`) destructured run the
// child component when the parameter is bound, before the parent's body; `props.children` runs
// it at its insert, after the body and the template code before it. Anything there the child
// observes (here a module binding the body writes) renders differently. A: destructured

let current = "none";
function Outlet() {
  console.log("outlet sees", current);
  return <span>{current}</span>;
}
function Doc(props: any) {
  current = "doc";
  return <main>{props.children}</main>;
}
export function App() {
  return (
    <Doc>
      <Outlet />
    </Doc>
  );
}
