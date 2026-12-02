// use server
// The directive's text elsewhere in the file (this comment) changes nothing: the escaped
// spelling is still not the directive.
export function make(x: number) {
  return async () => {
    "use\x20server";
    return x;
  };
}
