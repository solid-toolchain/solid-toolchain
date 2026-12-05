// Inside `with (object)` a name may resolve to the object's property: the pass bails
// (pass hygiene).
function read(o) {
  with (o) {
    return save;
  }
}
async function save() {
  "use server";
  return 1;
}
