// Issue #359: the module imports names the compiler gives its own helper imports. Each helper
// is imported under a fresh local (`_$insert2`); official 2.0.3 imports `insert as _$insert`
// beside the user's `_$insert`, a duplicate declaration the module fails to load with.
import { _$insert, _$template, _$createComponent, _$effect, _$escape, _$ssr, _$memo } from "solid-js";
declare const a: () => string, on: () => boolean;
const kinds = [_$insert, _$template, _$createComponent, _$effect, _$escape, _$ssr, _$memo]
  .map((helper) => typeof helper)
  .join();
export const Imported = () => (
  <div title={a()}>
    {a()}
    {kinds}
    {on() ? <b>yes</b> : <i>no</i>}
  </div>
);
