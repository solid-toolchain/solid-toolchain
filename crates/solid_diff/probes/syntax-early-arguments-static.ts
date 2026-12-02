// `arguments` in a static block, here in a server function's body: an early error, not a capture.
export class Store {
  static {
    const load = async () => {
      "use server";
      return arguments.length;
    };
    void load;
  }
}
