// Must come out equal: module-level roots reading `this` (undefined in a module), each in a
// declarator, so its value is wrapped in the `this` capture's arrow, which takes the root's SSR
// temps and DOM setup. They read `_self$`: they must follow `const _self$ = this;` (SSR wrote
// them before it, a TDZ error; the DOM hoisted the setup out of the arrow, an undeclared name).
let d = <p>{String(this)}</p>,
  f = <b title={String(this)}>{String(this)}</b>;
export const g = <i>{d}{f}</i>;
