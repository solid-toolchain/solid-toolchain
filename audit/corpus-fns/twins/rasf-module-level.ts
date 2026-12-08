"use server";
// require-async-server-function RASF-1 (solid-start apps/tests/src/functions/use-server-function-meta.ts:5).
// Main: silent ("nothing in a module-level `use server` file", #93). The return is `typeof …`,
// always a string, never a Promise, and encodable: a client call returns a Promise of it while
// TypeScript types the export as `string`. The nested twin below is reported.
import { getServerFunctionMeta } from "@solidjs/start";

export function serverFnWithMeta() {
  return typeof getServerFunctionMeta()?.id;
}
