// A `children` attribute beside JSX children that are only comments or a line break: those
// children are none (JSX drops an empty expression and a whitespace-only line), so the
// attribute is the children, as without them (and TypeScript reports no TS2710 here).
function Child(props) {
  return <a href={props.children}>link</a>;
}
export const ComponentComment = () => <Child children="/comment">{/* only a comment */}</Child>;
export const ComponentNewline = () => (
  <Child children="/newline">
  </Child>
);
export const ComponentEmpty = () => <Child children="/empty">{}</Child>;
export const ComponentNone = () => <Child children="/none"></Child>;
export const NativeComment = () => <div children="comment">{/* only a comment */}</div>;
export const NativeNewline = () => (
  <div children="newline">
  </div>
);
export const NativeNone = () => <div children="none"></div>;
export const NativeDynamic = (props) => <div children={props.label}>{/* c */}</div>;
export const NativeDynamicLines = (props) => (
  <div children={props.label}>
    {/* c */}
  </div>
);
// Real children replace the attribute.
export const ComponentText = () => <Child children="/attribute">/text</Child>;
export const NativeText = () => <div children="attribute">text</div>;
