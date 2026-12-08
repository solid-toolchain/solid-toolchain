// #353: JSX in a `children` attribute the universal transform does not render (shadowed by a
// later one, or beside children that render) is dropped with the attribute.
import { store } from "./s";

export const besideText = <view children={<b />}>x</view>;
export const besideHole = <view children={<b>{store.a}</b>}>{store.b}</view>;
export const shadowed = <view children={<b />} children={<i />} />;
export const shadowedDynamic = <div children={<b />} children={<i>{store.c}</i>} />;
export const shadowedByString = <view children={<b>{store.a}</b>} children="s" />;
