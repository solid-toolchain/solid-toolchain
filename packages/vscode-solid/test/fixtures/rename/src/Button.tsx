import type { JSX } from "solid-js";
export function Button(props: { label: string; children?: JSX.Element }) {
  return <button title={props.label}>{props.children}</button>;
}
