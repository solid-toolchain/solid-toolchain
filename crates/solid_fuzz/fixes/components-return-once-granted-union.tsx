// A type grant through a literal union and a type parameter's constraint: none of the values
// is `0`, `""`, `0n` or `NaN`.
export function Badge<T extends boolean>(props: { mode: "on" | "off" | 1 | 2n | true | null; on: T }) {
  return props.mode && <b>{props.on ? "on" : "off"}</b>;
}
