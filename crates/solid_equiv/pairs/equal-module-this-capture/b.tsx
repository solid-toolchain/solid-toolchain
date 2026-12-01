// Must come out equal: a.tsx with `this` written as the `undefined` it is in a module.
let d = <p>{String(undefined)}</p>,
  f = <b title={String(undefined)}>{String(undefined)}</b>;
export const g = <i>{d}{f}</i>;
