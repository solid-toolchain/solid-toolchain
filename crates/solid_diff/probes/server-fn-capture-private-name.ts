// A private name of a class around the server function exists only in that class body:
// extracted to module top level, `obj.#count` is a syntax error.
export class Counter {
  #count = 1;
  make() {
    return async (other: Counter) => {
      "use server";
      return other.#count;
    };
  }
}
