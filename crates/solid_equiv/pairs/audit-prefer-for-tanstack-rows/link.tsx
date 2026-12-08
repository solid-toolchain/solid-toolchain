import type { JSX } from "solid-js";
export function Link(props: { to: string; params: { postId: string }; children: JSX.Element }) {
  console.log("Link body", props.params.postId);
  return <a href={`${props.to}/${props.params.postId}`}>{props.children}</a>;
}
