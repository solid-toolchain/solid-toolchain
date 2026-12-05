// #170: `typeof first` written in a type. `typeof props.first` names the property's declared
// type, not the local's: no fix rewrites a type.
export function Copied({ first }: { first: string | undefined }) {
  let copy: typeof first = undefined;
  copy = first;
  return (
    <b>
      {first}
      {copy}
    </b>
  );
}
