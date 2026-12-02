// A content property (`innerHTML`, `textContent`, `innerText`) or a spread's `children` beside
// JSX children that render nothing (a line break, `{/* comments */}`, `{}`): those children are
// none (JSX drops them), so the property is the content, as without children, in every mode.
export const HtmlNewline = (props) => (
  <div innerHTML={props.html}>
  </div>
);
export const HtmlComment = (props) => <div innerHTML={props.html}>{/* c */}</div>;
export const HtmlStatic = () => (
  <div innerHTML="<b>static</b>">
  </div>
);
export const HtmlNone = (props) => <div innerHTML={props.html}></div>;
export const TextNewline = (props) => (
  <p textContent={props.text}>
  </p>
);
export const TextComment = (props) => <p textContent={props.text}>{/* c */}</p>;
export const TextEmpty = (props) => <p textContent={props.text}>{}</p>;
export const TextStatic = () => <p textContent="static">{/* c */}</p>;
export const InnerTextNewline = (props) => (
  <span innerText={props.text}>
  </span>
);
export const SpreadNewline = (props) => (
  <section {...props}>
  </section>
);
export const SpreadNone = (props) => <section {...props}></section>;
export const SpreadComment = (props) => <section {...props}>{/* c */}</section>;
// Real children replace the property.
export const HtmlText = (props) => <div innerHTML={props.html}>text</div>;
export const TextSpaces = (props) => <p textContent={props.text}> </p>;
