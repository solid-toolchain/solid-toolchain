function Child(props: { text: string }) {
  return <i>{props.text}</i>;
}

export function Narrowed(props: { text: string | number }) {
  const text = props.text;
  if (typeof text !== "string") return null;
  return (
    <b>
      <Child text={text} />
    </b>
  );
}
