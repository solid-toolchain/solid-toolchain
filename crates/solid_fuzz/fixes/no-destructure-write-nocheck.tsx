// @ts-nocheck
// #170 round 2 review: a write to a prop changes what the read the fix moves to the use sees,
// in a file TypeScript does not check too (round 2 guarded writes only where it narrows): the
// local holds "before", `props.inbox.value` reads "after".
function View(props) {
  const { value } = props.inbox;
  props.inbox = { value: "after" };
  return <b>{value}</b>;
}

export function App() {
  return <View inbox={{ value: "before" }} />;
}
