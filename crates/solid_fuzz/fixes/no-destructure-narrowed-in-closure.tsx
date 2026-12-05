// #170: the parameter's locals narrowed in the component's code and used in a handler. A local
// keeps its narrowing there; `props.first`, which the fix would write, does not (TS2339,
// TS18048).
export function Upper({ first }: { first: string | number }) {
  if (typeof first !== "string") return null;
  return <b onClick={() => console.log(first.toUpperCase())}>{first}</b>;
}

export function Length({ first }: { first?: string }) {
  if (!first) return null;
  return <b onClick={() => console.log(first.length)}>{first}</b>;
}

function assertString(value: unknown): asserts value is string {
  if (typeof value !== "string") throw new Error("not a string");
}

export function Asserted({ first }: { first: string | number }) {
  assertString(first);
  return <b onClick={() => console.log(first.toUpperCase())}>{first}</b>;
}

export function Dated({ first }: { first: Date | string }) {
  return (
    <i>
      {first instanceof Date && <b onClick={() => console.log(first.getTime())}>date</b>}
      {String(first)}
    </i>
  );
}

export function Later({ first }: { first: string | number }) {
  return (
    <b
      onClick={() => {
        if (typeof first === "string") setTimeout(() => console.log(first.toUpperCase()));
      }}
    >
      {first}
    </b>
  );
}
