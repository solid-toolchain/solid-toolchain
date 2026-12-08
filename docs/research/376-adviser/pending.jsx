import { Loading, createMemo } from "solid-js";
import { isServer } from "@solidjs/web";
const Content = () => {
  const data = createMemo(() => isServer ? new Promise(() => {}) : "ready");
  return <div data-probe="client" draggable>{data()}</div>;
};
export const App = () => <Loading fallback={<div data-probe="server" draggable="true" />}><Content /></Loading>;
