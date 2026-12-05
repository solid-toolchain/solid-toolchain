// #170 review: an assignment narrows the reference it writes by what it assigns, and a
// destructured discriminant narrows the object it was taken from. The local keeps what was
// narrowed where it was declared; the property read the fix would write is narrowed otherwise
// (TS2339).
export function AssignedBefore(props: {
  inbox: { value: string } | { value: number };
  replacement: { value: string };
}) {
  props.inbox = props.replacement;
  const { value } = props.inbox;
  return <b onClick={() => console.log(value.toUpperCase())}>{value}</b>;
}

export function AssignedAfter(props: { inbox: { value: string } | { value: number } }) {
  if (typeof props.inbox.value !== "string") return null;
  const { value } = props.inbox;
  props.inbox = { value: 42 };
  return <b>{value.toUpperCase()}</b>;
}

type U = { kind: "s"; value: string } | { kind: "n"; value: number };

export function Item({ item }: { item: U }) {
  const { kind } = item;
  if (kind !== "s") return null;
  return <b onClick={() => console.log(item.value.toUpperCase())}>{item.value}</b>;
}

export function Inbox(props: { inbox: U }) {
  const { kind } = props.inbox;
  if (kind !== "s") return null;
  const { value } = props.inbox;
  return <b onClick={() => console.log(value.toUpperCase())}>{value}</b>;
}
