function Tags(props: { tags: string[] }) {
  const [first, second] = props.tags;
  return (
    <b>
      {first}
      {second}
    </b>
  );
}

export function App() {
  return <Tags tags={["x", "y"]} />;
}
