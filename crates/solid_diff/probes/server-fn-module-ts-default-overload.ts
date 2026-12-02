"use server";
// Anonymous default overloads: the implementation gets the generated binding, the
// signatures go.
export default async function (id: string): Promise<number>;
export default async function (id: number): Promise<number>;
export default async function (id: any) {
  return Number(id);
}
