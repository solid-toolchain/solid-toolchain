// A class's heritage, computed keys and decorators are evaluated where the class is, with the
// enclosing `this`: inside a server arrow, that is the enclosing function's, so a capture.
export function make() {
  return async () => {
    "use server";
    class Item {
      [this.key]() {}
    }
    return Object.getOwnPropertyNames(Item.prototype)[1];
  };
}
