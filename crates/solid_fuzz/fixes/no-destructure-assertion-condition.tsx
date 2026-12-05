// #170 review: an assertion function narrows whatever it is given, not only a reference: a
// condition (`assert(typeof value === "string")`), an optional call's argument, a destructured
// discriminant compared there, an `in` test. A local keeps that narrowing in a handler;
// `props.value`, which the fix would write, does not (TS2339).
function assert(ok: unknown): asserts ok {
  if (!ok) throw new Error("failed");
}

function assertString(value: unknown): asserts value is string {
  if (typeof value !== "string") throw new Error("not a string");
}

const maybeAssert: ((value: unknown) => asserts value is string) | undefined = assertString;

export function Condition({ value }: { value: string | number }) {
  assert(typeof value === "string");
  return <b onClick={() => console.log(value.toUpperCase())}>{value}</b>;
}

export function Optional({ value }: { value: string | number }) {
  maybeAssert?.(value);
  return <b onClick={() => console.log(value.toUpperCase())}>{value}</b>;
}

type Inbox = { kind: "s"; value: string } | { kind: "n"; value: number };

export function Discriminant(props: { inbox: Inbox }) {
  const { kind, value } = props.inbox;
  assert(kind === "s");
  return <b onClick={() => console.log(value.toUpperCase())}>{value}</b>;
}

export function In(props: { inbox: { value: { s: string } | { n: number } } }) {
  const { value } = props.inbox;
  assert("s" in value);
  return <b onClick={() => console.log(value.s.length)}>{value.s}</b>;
}
