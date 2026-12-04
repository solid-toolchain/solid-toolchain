type Action = { kind: "a"; payload: { x: string } } | { kind: "b"; payload: null };

export function Payload({ kind, payload }: Action) {
  return kind === "a" ? <b>{payload.x}</b> : null;
}

export function Guarded(props: { action: Action; off?: boolean }) {
  const { kind, payload } = props.action;
  if (props.off || kind !== "a") return null;
  return <b>{payload.x}</b>;
}
