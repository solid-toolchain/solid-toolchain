// A nested function declaration nothing references never runs, so its read of `x` is no
// capture. Referenced anywhere, even from code that never runs, it would be.
export function make(x: number) {
  return async () => {
    "use server";
    function unused() {
      return x;
    }
    return 42;
  };
}
