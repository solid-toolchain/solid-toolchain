function Entry(props: { entry: [string, boolean, number] }) {
  const [label, , count] = props.entry;
  return (
    <b>
      {label}:{count}
    </b>
  );
}

export function App() {
  return <Entry entry={["x", true, 2]} />;
}
