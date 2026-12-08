// The reported twin: the same function with a function-level directive.
import { getServerFunctionMeta } from "@solidjs/start";

export function serverFnWithMeta() {
  "use server";
  return typeof getServerFunctionMeta()?.id;
}
