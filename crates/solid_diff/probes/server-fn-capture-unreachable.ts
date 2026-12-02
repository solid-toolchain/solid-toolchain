// References that provably never run are no capture: an operand or branch a literal test rules
// out, and statements after a `return` in the same list. A hoisted function declaration there
// still counts (it can be called from before the `return`).
export function make(x: number, y: number) {
  return async () => {
    "use server";
    const a = false && x;
    const b = true || x;
    const c = "set" ?? x;
    const d = 0 ? x : 1;
    if (!1) {
      return x;
    } else {
      void 0;
    }
    return [a, b, c, d, helper()];
    console.log(x, this);
    function helper() {
      return 2;
    }
  };
}
