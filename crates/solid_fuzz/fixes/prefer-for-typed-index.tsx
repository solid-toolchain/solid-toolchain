export function Typed(props: { items: string[] }) {
  return <ul>{Array.from(props.items).map((x: string, i: number) => <li>{x}{i}</li>)}</ul>;
}
