// A direct eval inside an extracted function reads the module scope the pass adds bindings
// to: the pass bails (pass hygiene).
import { secret } from "./server-only";

export const run = async (code: string) => {
  "use server";
  return eval(code) ?? secret;
};
