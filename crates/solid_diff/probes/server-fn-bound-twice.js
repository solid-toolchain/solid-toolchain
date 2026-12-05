// A function declaration whose name a `var`, a parameter or another declaration of its
// function also binds stays a declaration; a server function there would move one declaration
// of its name, so the pass bails (pass hygiene, #177).
export function outer() {
  var f = 1;
  function f() {
    return 2;
  }
  return f;
}
export function param(save) {
  async function save() {
    "use server";
    return 1;
  }
  return save;
}
export function last() {
  function act() {
    return 2;
  }
  async function act() {
    "use server";
    return 3;
  }
  return act;
}
export function overridden() {
  async function act() {
    "use server";
    return 1;
  }
  function act() {
    return 2;
  }
  return act;
}
