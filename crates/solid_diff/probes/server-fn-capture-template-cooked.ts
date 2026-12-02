// A template literal is its cooked value: `\<newline>` is a line continuation, the empty
// string, which is falsy, so `|| x` reads the enclosing parameter: a capture.
export function make(x: number) {
  return async () => {
    "use server";
    return `\
` || x;
  };
}
