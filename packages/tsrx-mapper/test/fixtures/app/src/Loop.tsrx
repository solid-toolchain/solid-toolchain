// The error is in what the projection generates: `@for` over a number becomes
// `<For each={…}>`, and the type error is reported on generated code.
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
