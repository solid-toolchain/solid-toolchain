// `super` outside every method is an early error, not a capture of an enclosing method's.
export const read = async () => {
  "use server";
  return super.x;
};
