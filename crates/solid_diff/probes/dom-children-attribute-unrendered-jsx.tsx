// #353: JSX in a `children` attribute the element does not render (a void element's, or one
// beside children that render) is dropped with the attribute, as the SSR build drops it.
import { store } from "./s";

export const voidJsx = <br children={<b />} />;
export const voidDynamic = <br children={<b>{store.a}</b>} />;
export const besideText = <div children={<b />}>x</div>;
export const besideHole = <div children={<b>{store.a}</b>}>{store.b}</div>;
export const twice = <div children={<b />} children={<i />} />;
export const shadowedThenString = <div children={<b class="c" />} children="s" />;
export const nested = <section><img children={<b>{store.a}</b>} /><p children={<u />}>t</p></section>;
export const promotedJsx = <div children={<b>{store.a}</b>} />;
export const promotedAfterShadow = <div children={<i />} children={<b>{store.b}</b>} />;
