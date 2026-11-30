// CRLF line endings: positions after each \r\n must stay right.
export function Crlf(props: { n: number }) @{
  const label = "é🚀";
  <ul>
    @for (const x of props.n) {
      <li>{label}{x}</li>
    }
    @if (props.n) {
      <p>{props.n.trim()}</p>
    }
  </ul>
}
