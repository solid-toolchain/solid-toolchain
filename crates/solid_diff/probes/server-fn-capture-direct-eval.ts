// A direct `eval` in a server function nested in a function reads the enclosing scopes:
// extracted to module top level, `x` is gone (a ReferenceError). Nothing tells what the code
// names, so it is a capture.
export function make(x: number) {
  return async () => {
    "use server";
    return eval("x");
  };
}
