// A namespace body cannot hold `export { f }`: an exported function is hoisted as
// `export const f = function f() {}`, its overloads with it.
const offset = 1;
namespace Tools {
  export function sum(a: number, b: number): number;
  export function sum(a: any, b: any) {
    return a + b;
  }
  function local() {
    return sum(offset, 1);
  }
  export async function remote(value: number) {
    "use server";
    return value + offset;
  }
  export namespace Nested {
    export function twice(value: number) {
      return value * 2 + local();
    }
  }
}
export const run = (value: number) => Tools.remote(Tools.Nested.twice(value));
