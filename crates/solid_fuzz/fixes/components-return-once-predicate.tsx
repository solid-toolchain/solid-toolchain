// #170 review: a `this is` predicate narrows a props object proven not a union (to its
// intersection with the predicate's type). The `<Show>` child is typed outside the condition
// and loses it (TS2339); the conditional kept in a fragment does not. Nine aliases read before
// the predicate are all followed.
const c0 = Math.random() > 0.01;
const c1 = Math.random() > 0.01;
const c2 = Math.random() > 0.01;
const c3 = Math.random() > 0.01;
const c4 = Math.random() > 0.01;
const c5 = Math.random() > 0.01;
const c6 = Math.random() > 0.01;
const c7 = Math.random() > 0.01;
const c8 = Math.random() > 0.01;

interface Props {
  flag: boolean;
  inbox: { value: string | number };
  ready(): this is { inbox: { value: string } };
}

export function View(props: Props) {
  return props.flag && c0 && c1 && c2 && c3 && c4 && c5 && c6 && c7 && c8 && props.ready() ? (
    <b>{props.inbox.value.toUpperCase()}</b>
  ) : (
    <i />
  );
}
