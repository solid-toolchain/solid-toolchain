// A function declaration whose name a `var`, a parameter or another declaration of its
// function also binds stays a declaration; a server function there becomes a `var` (the last
// declaration of its name) or an expression bound to nothing (one a later declaration overrides).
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
