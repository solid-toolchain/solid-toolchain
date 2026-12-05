// @ts-nocheck2
// #170 review: TypeScript 7 reads the line above as `@ts-nocheck`; TypeScript 6 reads no pragma
// there and checks the file. The narrowing must be kept for it (TS2339 in TypeScript 6).
export function Upper({ first }: { first: string | number }) {
  if (typeof first !== "string") return null;
  return <b onClick={() => console.log(first.toUpperCase())}>{first}</b>;
}
