// An optional call of `eval` is never a direct eval (it reads the global scope alone): the
// pass compiles the module; client removal cannot tell, and skips (a warning in dev).
import { secret } from "./server-only";

export const run = async () => {
  "use server";
  return secret;
};

export function evaluate(code: string) {
  return eval?.(code);
}
