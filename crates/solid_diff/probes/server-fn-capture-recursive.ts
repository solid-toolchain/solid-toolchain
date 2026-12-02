// A marked declaration nested in a function reads its own name: bubbling makes it a named
// function expression, extracted whole, where the name is the function itself. No capture.
export function make() {
  async function fib(n: number): Promise<number> {
    "use server";
    return n < 2 ? n : (await fib(n - 1)) + (await fib(n - 2));
  }
  return fib;
}
