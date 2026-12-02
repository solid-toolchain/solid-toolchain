// A test that is not a literal proves nothing: the operand may run, so it is a capture.
export function make(x: number, flag: boolean) {
  const off = false;
  return async () => {
    "use server";
    return off && x;
  };
}
