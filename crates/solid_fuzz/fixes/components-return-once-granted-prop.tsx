// A type grant (T-gates, adviser rulings 2026-12-07 §4): `open` is typed `boolean`, so it is
// never `0`, `""`, `0n` or `NaN` and `<Show when={props.open}>` renders what `props.open && …`
// does. The `<Show>` is offered only with the type layer (`type_granted_fixes_keep_their_contract`).
export function Dialog(props: { open: boolean; title: string }) {
  return props.open && <dialog open>{props.title}</dialog>;
}
