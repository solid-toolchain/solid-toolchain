// Arrows outside every function and class read the module's `this`, which extraction keeps:
// no capture, at the top or nested in other arrows.
export const top = async () => {
  "use server";
  return this;
};
export const nested = () => async () => {
  "use server";
  return this === undefined;
};
