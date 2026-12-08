// Issue #359: top-level bindings, one exported, and a component tag spell helpers' locals.
// Each helper is imported under a fresh local and the tag stays the user's component;
// official 2.0.3 declares each name twice, an early error.
declare const a: () => string;
export const _$insert = "exported";
const _$template = "top";
const _$createComponent = (props: { children?: unknown }) => <em>{props.children}</em>;
export const Top = () => (
  <div title={a()}>
    {a()}
    {_$insert}
    {_$template}
    <_$createComponent>{a()}</_$createComponent>
  </div>
);
