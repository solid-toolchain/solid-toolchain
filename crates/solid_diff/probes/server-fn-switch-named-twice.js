// #177: sloppy code declares a server function's name twice in a `switch`'s cases; the last
// declaration is the binding (`run()` is 2 as written). Hoisted, one declaration would shadow
// the other or declare the name twice: the pass bails (pass hygiene).
function run() {
  switch (0) {
    case 0:
      return save();
    case 1:
      function save() {
        return 1;
      }
    case 2:
      function save() {
        "use server";
        return 2;
      }
  }
}
