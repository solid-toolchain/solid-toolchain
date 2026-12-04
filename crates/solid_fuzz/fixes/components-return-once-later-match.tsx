type User = { admin: boolean };

export function Role(props: { user?: User }) {
  return !props.user ? <i>login</i> : props.user.admin ? <b>admin</b> : <u>user</u>;
}
