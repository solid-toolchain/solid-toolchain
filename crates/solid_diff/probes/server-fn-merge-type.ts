// Values named as a type before them. The client drops the function `parse` (past its
// interface), keeps the binding of the `let` `reset` writes (not its value), and keeps the class
// whose static block runs and the `const` whose initializer runs.
import { db } from "./db.server";

interface parse {
  input: string;
}
function parse(input: string) {
  return db.parse(input);
}

type query = () => string;
let query: query = () => db.run();

interface Helper {
  value: string;
}
class Helper {
  value = "";
  static {
    globalThis.dispatchEvent(new Event("ready"));
  }
}

type token = number;
const token: token = globalThis.dispatchEvent(new Event("ready")) ? 1 : 0;

export async function list(input: string) {
  "use server";
  return [parse(input), query(), new Helper(), token];
}

export function reset() {
  query = () => "client";
}
