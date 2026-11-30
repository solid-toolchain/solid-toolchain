// solid-js is not installed: the generated helper import cannot resolve, and the error is
// reported at the first construct that needs the helper (`@for`), not in virtual code.
export function List(props: { rows: string[] }) @{
  <ul>
    @for (const row of props.rows) {
      <li>{row}</li>
    }
  </ul>
}
