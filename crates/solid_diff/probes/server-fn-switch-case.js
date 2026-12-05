// A function declared in a `switch` case belongs to the whole `switch` block: another case may
// call it, so it stays a declaration. A server function there is hoisted into a block around
// the `switch`, and a discriminant that reads its name is evaluated first, outside that block.
const save = 5;
export function run(n) {
  switch (n) {
    case 0:
      return helper();
    case 1:
      function helper() {
        return 1;
      }
  }
}
export function pick(n) {
  label: switch (save + n) {
    case 5:
      break label;
    case 6:
      async function save() {
        "use server";
        return 1;
      }
    default:
      return save;
  }
  return 0;
}
