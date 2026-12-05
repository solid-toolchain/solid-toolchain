// #170 review: a test written before a loop's own test in source order (a `do`'s body, a
// `for`'s initializer) narrows the local too. A local keeps that narrowing in a function
// created there; `props.value`, which the fix would write, does not (TS2339).
export function DoWhile({ value }: { value: string | number }) {
  do {
    if (typeof value !== "string") break;
    return <b onClick={() => console.log(value.toUpperCase())}>{value}</b>;
  } while (Math.random() > 0.5);
  return <b>{value}</b>;
}

export function ForInit({ value }: { value: string | number }) {
  for (
    const text = typeof value === "string" ? () => value.toUpperCase() : () => "";
    Math.random() > 0.5;

  ) {
    return (
      <b>
        {text()}
        {value}
      </b>
    );
  }
  return <b>{value}</b>;
}
