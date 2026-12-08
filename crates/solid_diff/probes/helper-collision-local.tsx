// Issue #359: a binding or parameter in the component spells a helper's local. Each helper is
// imported and called under a fresh local; official 2.0.3 calls the user's binding (`"mine"(…)`,
// a TypeError) where it shadows the import.
declare const a: () => string, on: () => boolean;
export function Nested() {
  const _$insert = "mine", _$effect = "also", _$setAttribute = "too";
  return (
    <div title={a()}>
      {a()}
      {on() ? _$insert : _$effect}
      {_$setAttribute}
    </div>
  );
}
export function Param(props: { v: string }, _$insert = "param", _$createComponent = "own") {
  return (
    <p>
      {props.v}
      {_$insert}
      <Nested />
      {_$createComponent}
    </p>
  );
}
