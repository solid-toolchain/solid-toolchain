import { isServer } from "@solidjs/web";
const Pre = () => { const extra = isServer ? null : <i data-x />; void extra; return <b />; };
const Target = () => <div data-probe="target" draggable />;
const Keyword = () => <div data-probe="keyword" draggable="true" />;
export const App = () => <main><Pre /><Target /><Keyword /></main>;
