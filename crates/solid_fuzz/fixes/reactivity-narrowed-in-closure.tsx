// #170 for `solid/reactivity`: a snapshot narrowed in the component's code and used in a
// handler. Its fix reads the source at one use, which would lose the narrowing there; the rule
// withholds it (a test of the binding guards every use: `withhold_unsafe_fixes`).
export function Upper(props: { text: string | number }) {
  const text = props.text;
  if (typeof text !== "string") return null;
  return <b onClick={() => console.log(text.toUpperCase())}>{text}</b>;
}

export function Length(props: { text?: string }) {
  const text = props.text;
  if (text === undefined) return null;
  return <b onClick={() => console.log(text.length)}>{text}</b>;
}

export function Aliased(props: { text: string | number }) {
  const text = props.text;
  const ok = typeof text === "string";
  return <b onClick={() => console.log(ok && text.toUpperCase())}>{text}</b>;
}
