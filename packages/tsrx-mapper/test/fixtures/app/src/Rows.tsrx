// A type error inside a control-flow body: `row` is a string.
export function Rows(props: { rows: string[] }) @{
  <ul>
    @for (const row of props.rows) {
      <li>{row.toFixed(1)}</li>
    }
  </ul>
}
