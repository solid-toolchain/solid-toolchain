// Issue 09, form 1: a `For` prop used as a tag in one function; `@for` and `@switch` in another.
// Legacy keys built-in shadowing by span start, so `B`'s generated tags were written bare; `A`'s
// `For` binding makes `B`'s `@for` import Solid's `For` under an alias.
export function A({ For, items }) @{
  <For each={items}>{(item) => <b>{item}</b>}</For>
}

export function B({ items, mode }) @{
  <ul>
    @for (const item of items; key item) {
      <li>{item}</li>
    }
    @switch (mode) {
      @case "a": { <p>a</p> }
      @default: { <p>other</p> }
    }
  </ul>
}
