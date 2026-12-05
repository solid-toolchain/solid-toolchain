// A namespace merges into a helper hoisted as itself; the client drops `query` and its
// server-only import, and keeps the namespace.
import { db } from "./db.server";

function query(sql: string) {
  return db.run(sql);
}
namespace query {
  export const label = "q";
}

export async function list() {
  "use server";
  return query("s");
}
