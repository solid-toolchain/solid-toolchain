// #170: a prop's value destructured, its locals (or the value itself) narrowed in the
// component's code and used in a handler. `props.inbox.a`, which the fix would write there, is
// not narrowed (TS2339, TS18048; TS2532 under `noUncheckedIndexedAccess` for an index
// signature's member).
export function Member(props: { inbox: { a: string | number } }) {
  const { a } = props.inbox;
  if (typeof a !== "string") return null;
  return <b onClick={() => console.log(a.toUpperCase())}>{a}</b>;
}

type Value = { kind: "n"; value: number } | { kind: "s"; value: string };

export function Sibling(props: { inbox: Value }) {
  const { kind, value } = props.inbox;
  if (kind !== "n") return null;
  return <b onClick={() => console.log(value.toFixed(1))}>{value}</b>;
}

export function Source(props: { inbox?: { a: string } }) {
  if (!props.inbox) return null;
  const { a } = props.inbox;
  return <b onClick={() => console.log(a.length)}>{a}</b>;
}

export function Indexed(props: { labels: Record<string, string> }) {
  const { title } = props.labels;
  if (!title) return null;
  return <b onClick={() => console.log(title.length)}>{title}</b>;
}
