function Initial(props: { name: string }) {
  const [first] = props.name;
  return <b>{first}</b>;
}

export function App() {
  return <Initial name={"\u{1F600}ok"} />;
}
