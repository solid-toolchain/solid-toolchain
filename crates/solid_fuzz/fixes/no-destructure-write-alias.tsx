// #170 round 2 review: a write through an alias of a props member (`const alias =
// props.inbox`) changes what the read the fix moves to the use sees: the local holds
// "before", `props.inbox.value` reads "after".
function View(props: { inbox: { value: string } }) {
  const { value } = props.inbox;
  const alias = props.inbox;
  alias.value = "after";
  return <b>{value}</b>;
}

export function App() {
  return <View inbox={{ value: "before" }} />;
}
