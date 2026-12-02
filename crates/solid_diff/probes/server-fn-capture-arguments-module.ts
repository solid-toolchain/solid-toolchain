// `arguments` in an arrow outside every function does not exist in place or where it runs:
// still an error, which says so rather than naming an enclosing function.
export const top = async () => {
  "use server";
  return arguments.length;
};
