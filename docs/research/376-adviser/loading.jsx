import { Loading, createMemo } from "solid-js";
const Content = () => {
  const d = createMemo(async () => { await new Promise(r => setTimeout(r, 20)); return "x"; });
  return <div data-probe="target" draggable>{d()}</div>;
};
export const App = () => <main><Loading fallback={<div data-probe="fallback" draggable="true" />}><Content /></Loading></main>;
