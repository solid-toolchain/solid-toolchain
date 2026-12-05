"use server";
// TypeScript erases an ambient declaration and a type: neither is an export to register.
export declare const limit = 10;
export declare let flags: number[];
interface Shape {
  n: number;
}
type Alias = Shape;
export { Shape, type Alias as A };
export default interface Props {}
export async function area(s: Shape) {
  return s.n * 2;
}
