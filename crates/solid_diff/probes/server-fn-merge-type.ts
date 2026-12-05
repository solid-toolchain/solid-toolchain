// Values named as a type before them, removed as without the type (#219). The client drops the
// function `parse` (past its interface), keeps the binding of the `let` `reset` writes (not its
// value), and drops the class and the `const` only the server function reads, their static block
// and initializer with them, as it drops them with no type.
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
