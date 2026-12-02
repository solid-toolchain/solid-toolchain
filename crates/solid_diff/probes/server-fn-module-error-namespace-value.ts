"use server";
// A namespace with a value is still a runtime declaration, types beside it or not.
export namespace Config {
  export type Key = string;
  export const timeout = 10;
}
export async function save() {}
