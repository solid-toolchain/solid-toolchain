function Tags(props: { tags: string[] | Set<string> }) {
  const [first] = props.tags;
  return <b>{first}</b>;
}

export function App() {
  return <Tags tags={new Set(["x", "y"])} />;
}
