// The class's own `this` in methods, field initializers and static blocks, and the module's in
// a module-level arrow's class heritage, are no capture.
export function make() {
  return async () => {
    "use server";
    class Item {
      static created = this.name;
      value = this;
      static {
        this.ready = true;
      }
      read() {
        return [this, arguments.length];
      }
    }
    return new Item().read();
  };
}
export const top = async () => {
  "use server";
  class Base {}
  class Item extends (this ?? Base) {
    [this === undefined ? "a" : "b"]() {}
  }
  return Item;
};
