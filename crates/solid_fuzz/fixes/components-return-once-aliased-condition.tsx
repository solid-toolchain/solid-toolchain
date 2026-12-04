export function Profile(props: Readonly<{ user?: { name: string } }>) {
  const none = !props.user;
  return none ? <b>none</b> : <i>{props.user.name}</i>;
}

export function Guarded(props: Readonly<{ user?: { name: string } }>) {
  const none = !props.user;
  if (none) return <b>none</b>;
  return <i>{props.user.name}</i>;
}

export function Value(props: { readonly value: string | number }) {
  const str = typeof props.value === "string";
  return str ? <b>{props.value.toUpperCase()}</b> : <i>{props.value.toFixed(1)}</i>;
}

interface Admin {
  readonly user?: { admin: boolean };
}

export function Badge(props: Admin) {
  const ok = !!props.user;
  return ok && <i>{props.user.admin ? "admin" : "user"}</i>;
}
