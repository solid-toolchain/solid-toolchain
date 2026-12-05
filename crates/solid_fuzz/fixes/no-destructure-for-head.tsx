// #170 round 2 review: a `for…of` or `for…in` head assigns its target, and TypeScript narrows
// the reference by what it assigns. The local keeps what it was narrowed to where it was
// declared; the property read the fix would write is a number after the `for…of` head
// (TS2339 on `toUpperCase`) and a string after the `for…in` one (TS2551 on `toFixed`). At run
// time the moved read sees the written value (SSR threw `toUpperCase is not a function`).
export function ForOf(props: { inbox: { value: string } | { value: number } }) {
  if (typeof props.inbox.value !== "string") return null;
  const { value } = props.inbox;
  for (props.inbox of [{ value: 42 }]) {
    return <b>{value.toUpperCase()}</b>;
  }
  return <b>{value}</b>;
}

export function ForIn(props: { inbox: { value: string | number } }) {
  if (typeof props.inbox.value !== "number") return null;
  const { value } = props.inbox;
  for (props.inbox.value in { a: 1 }) {
    return <b>{value.toFixed(1)}</b>;
  }
  return <b>{value}</b>;
}
