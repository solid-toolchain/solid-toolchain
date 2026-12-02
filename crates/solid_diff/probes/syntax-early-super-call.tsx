// `super()` outside a derived class's constructor is an early error.
class Base {}
export class Child extends Base {
  view() {
    super();
    return <p>child</p>;
  }
}
