import { Errored } from "solid-js";
import { isServer } from "@solidjs/web";
const Content = () => { if (isServer) throw new Error("server branch"); return <div data-probe="client" draggable />; };
export const App = () => <Errored fallback={() => <div data-probe="server" draggable="true" />}><Content /></Errored>;
