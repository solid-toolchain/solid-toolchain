// #204: an anonymous default export's server function is extracted as the expression it then
// is, named `anonymous`, its overload signatures dropped with it, and what only it used leaves
// the client build. Upstream 2.0.3 leaves it in place, so its body ships to the client.
import { db } from "./db.server";

const secret = (id: string) => db.read(id);

export default function (id: string): Promise<string>;
export default function (id: number): Promise<string>;
export default async function (id: any) {
  "use server";
  return secret(String(id));
}
