// The same read is a capture when the name is assigned: in place it reads the enclosing
// binding, which may hold another function by then.
export function make(other: () => Promise<number>) {
  async function count(): Promise<number> {
    "use server";
    return typeof count;
  }
  count = other;
  return count;
}
