// A template literal is its cooked value: `\<newline>` is the empty string, so `&& x` never
// runs and reads nothing.
export function make(x: number) {
  return async () => {
    "use server";
    return `\
` && x;
  };
}
