// Private names of classes inside the server function are its own.
export function make() {
  return async () => {
    "use server";
    class Box {
      #value = 1;
      static has(box: object) {
        return #value in box;
      }
      read() {
        return this.#value;
      }
    }
    return Box.has(new Box()) && new Box().read();
  };
}
