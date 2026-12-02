// `new.target` in a marked arrow is the enclosing function's: extracted to module top level it
// is a syntax error, so the server module would fail to load.
export function make() {
  return async () => {
    "use server";
    return new.target?.name;
  };
}
