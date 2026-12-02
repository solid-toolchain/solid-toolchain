// Literal-constant tests prove code dead: a loop whose test is false never runs its body,
// an `if` whose literal test takes a `return` ends the list, and a regexp, array or object
// literal is truthy. None of these reads of `x` runs, so none is a capture.
export function make(x: number) {
  return async () => {
    "use server";
    while (false) {
      console.log(x);
    }
    for (; 0; x++) {
      console.log(x);
    }
    const a = /x/ ? 40 : x;
    const b = [] || x;
    const c = ({}) ? 2 : x;
    if (true) return a + c + (b.length as number);
    return x;
  };
}
