// Audit: kobalte popper-arrow.tsx:123, style-prop's object fix on an <svg> handed to a component.
import { createSignal, type JSX } from "solid-js";
function Poly(props: { children: JSX.Element; size: number }) {
  return <div style={{ "font-size": `${props.size}px` }}>{props.children}</div>;
}
export function Arrow() {
  const [size, setSize] = createSignal(10);
  return (
    <>
      <Poly size={size()}>
        <svg display="block" viewBox="0 0 30 30" style={{"transform":"scale(1.02)"}}>
          <g transform="rotate(0)"><path fill="none" d="M0 0" /></g>
        </svg>
      </Poly>
      <button onClick={() => setSize(20)}>grow</button>
    </>
  );
}
