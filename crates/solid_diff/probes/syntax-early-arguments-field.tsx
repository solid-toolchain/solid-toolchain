// `arguments` in a class field initializer is an early error (oxc's parser leaves it to its
// semantic checker): a parse error, not a module that fails to load.
export class Counter {
  count = () => arguments.length;
  render() {
    return <div>{this.count()}</div>;
  }
}
