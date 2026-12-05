// #170: a condition held in a `const` narrows a local (TS 4.4's aliased conditions), never a
// property read: `props.first` in the local's place is not narrowed, even where it is tested
// (TS2339).
export function Aliased({ first }: { first: string | number }) {
  const isString = typeof first === "string";
  return <b>{isString ? first.toUpperCase() : null}</b>;
}

export function AliasedInHandler({ first }: { first: string | number }) {
  return (
    <b
      onClick={() => {
        const ok = typeof first === "string";
        if (ok) console.log(first.toUpperCase());
      }}
    >
      {first}
    </b>
  );
}
