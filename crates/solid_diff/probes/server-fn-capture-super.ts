// `super` in a marked arrow is the enclosing method's: extracted, a syntax error.
class Base {
  greet() {
    return "hi";
  }
}
export class Child extends Base {
  make() {
    return async () => {
      "use server";
      return super.greet();
    };
  }
}
