// At module top level a direct `eval` sees what it sees where the function is extracted to,
// and an indirect one sees only globals: neither is a capture.
const x = 41;
export const read = async () => {
  "use server";
  return eval("x") + (0, eval)("1");
};
