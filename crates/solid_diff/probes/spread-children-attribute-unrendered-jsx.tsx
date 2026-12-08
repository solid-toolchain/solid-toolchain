// #353: beside a spread, JSX the element does not render is dropped with the roots in it: on the
// server, a prop the spread omits (`children` beside JSX children, `prop:`, an event handler);
// in the universal transform, a static `children` before the spread that is not the child.
import { store } from "./s";

export const besideText = <div {...store.p} children={<b />}>x</div>;
export const before = <div children={<b>{store.a}</b>} {...store.p}>{store.b}</div>;
export const nested = <div {...store.p} children={<b />}>{store.a}<i children={<u />}>t</i></div>;
export const property = <div {...store.p} prop:x={<b />} />;
export const handler = <div {...store.p} onClick={<b />} />;
export const shadowed = <div children={<b />} children={<i />} {...store.p} />;
export const promoted = <div children={<i />} children={<b>{store.a}</b>} {...store.p} />;
export const after = <div {...store.p} children={<b />}>x</div>;
