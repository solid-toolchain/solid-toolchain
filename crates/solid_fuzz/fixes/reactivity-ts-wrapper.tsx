function Child(props: { text: string }) {
  return <i>{props.text}</i>;
}

export function Wrapped(props: { text?: string }) {
  const a = props.text!;
  const b = props.text as string;
  return (
    <b>
      <Child text={a} />
      <Child text={b} />
    </b>
  );
}
