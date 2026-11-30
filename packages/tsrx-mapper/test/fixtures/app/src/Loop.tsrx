// The error is in what the projection generates: `@for` over a number becomes
// `<For each={…}>`; the generated `each=` is an atom for the authored iterable, so the error
// is reported on `props.total`.
export function Loop(props: { total: number }) @{
  <ol>
    @for (const item of props.total) {
      <li>{item}</li>
    }
    @if (props.total > 1) {
      <p>{props.total.toUpperCase()}</p>
    }
  </ol>
}
