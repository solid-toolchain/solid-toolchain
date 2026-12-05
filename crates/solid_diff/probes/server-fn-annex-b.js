// A sloppy script's function declared in a block is also bound in its function (Annex B):
// `typeof helper` is "function" once the block ran. Turned into a `const` of the block, it is
// "undefined": the pass bails (pass hygiene).
function run(n) {
  if (n) {
    function helper() {
      return 1;
    }
  }
  return typeof helper;
}
async function save() {
  "use server";
  return run(1);
}
