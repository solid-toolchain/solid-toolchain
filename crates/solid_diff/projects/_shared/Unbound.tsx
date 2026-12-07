// An unbound component tag: a built-in only if the build's `builtIns` lists it.
export function Maybe(props: { when: boolean; name: string }) {
  return (
    // @ts-expect-error Show is the compiler's built-in here
    <Show when={props.when}>
      <p className="name">{props.name}</p>
      <b></b>
    </Show>
  );
}
