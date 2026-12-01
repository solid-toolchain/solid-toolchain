// Issue 09, form 2: a `Switch` prop in scope of `A`'s own `@switch`, which still renders Solid's
// `Switch` (imported under an alias, as is `B`'s, since the module binds the name).
export function A({ Switch, mode }) @{
  <div>
    @switch (mode) {
      @case "a": { <p>a</p> }
      @default: { <p>other</p> }
    }
  </div>
}

export function B({ mode }) @{
  <div>
    @switch (mode) {
      @case "a": { <p>a</p> }
      @default: { <p>other</p> }
    }
  </div>
}
