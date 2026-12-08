// #362: a component with overload signatures is hoisted and becomes `const F = $$component(…)`,
// so its signatures are dropped (each would declare `F` a second time in the TypeScript output;
// the const's type is inferred from the implementation). Upstream 2.0.3 keeps them. Exported,
// local and default-exported components; a function that is no component keeps its signatures.
import type { JSX } from "solid-js";

export function Overloaded(): JSX.Element;
export function Overloaded(a: number): JSX.Element;
export function Overloaded(a?: number) {
  return <div>{a}</div>;
}

function Local(): JSX.Element;
function Local(a?: string) {
  return <span>{a}</span>;
}

export function format(a: number): string;
export function format(a: string): string;
export function format(a: any) {
  return String(a);
}

export default function Main(): JSX.Element;
export default function Main(props?: { x: number }) {
  return (
    <p>
      <Local />
      <Overloaded a={props?.x} />
      {format(1)}
    </p>
  );
}
