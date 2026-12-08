// #355: beside a spread, the server runs a `ref` only where evaluating it calls something (in the
// markup thunk); any other is dropped with the roots in it, as the official compiler drops it.
// The client builds evaluate every one.
import { store } from "./s";

let calls = 0;
const f = () => calls++;
const C = () => <i>c</i>;

export const element = <div {...store.p} ref={<b />} />;
export const fragment = <div {...store.p} ref={<><b /></>} />;
export const conditional = <div {...store.p} ref={store.a ? <b /> : undefined} />;
export const component = <div {...store.p} ref={<C />} />;
export const before = <div ref={<b />} {...store.p}>x</div>;
export const calling = <div {...store.p} ref={(f(), <b />)} />;
export const holeCall = <div {...store.p} ref={<b>{f()}</b>} />;
