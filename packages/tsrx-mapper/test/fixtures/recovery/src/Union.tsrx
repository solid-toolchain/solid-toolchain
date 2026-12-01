interface User {
  role: "admin"  "member";
}
export function Badge(props: { user: User }) @{
  <p>{props.user.role}</p>
}
