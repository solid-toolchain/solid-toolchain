// @for with index, key and @empty; the iterable, the key and the bodies.
type Row = { id: number; name: string };
export function For(props: { rows: Row[]; total: number }) @{
  <ul>
    @for (const row of props.rows; index i; key row().nope) {
      <li>{i().toUpperCase()}</li>
    } @empty {
      <li>{props.total.trim()}</li>
    }
    @for (const n of props.total; index i) {
      <li>{n}{i}</li>
    }
  </ul>
}
