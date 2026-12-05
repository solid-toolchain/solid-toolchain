// A direct eval anywhere in the module could read the bindings the pass adds or assign a
// declaration it turns into a `const`: the pass bails (pass hygiene).
import { secret } from "./server-only";

export const run = async () => {
  "use server";
  return secret;
};

export function evaluate(code: string) {
  return eval(code);
}
