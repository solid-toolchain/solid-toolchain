// A native element with a spread and a stateful property's default (upstream c70acfd,
// solidjs/solid#5347): on the server the default writes the attribute's name (`defaultChecked`
// -> `checked`) in the sources and in the baked tail alike, and the live property beside it is
// the client's, dropped with the roots in it, before or after any source. A tag where the
// default is not a DOM property (`<select>`, a custom element) keeps both names.
declare const props: any, rest: any, label: string;
declare function sig(): any;
declare function live(): boolean;
export const tailLiteral = <input {...props} defaultChecked />;
export const tailDynamic = <input {...props} defaultValue={sig()} />;
export const tailFalse = <input {...props} defaultChecked={false} />;
export const tailOption = <option {...props} defaultSelected>{label}</option>;
export const tailMuted = <video {...props} defaultMuted />;
export const audioMuted = <audio {...props} defaultMuted={sig()} />;
export const sourceDefault = <input defaultChecked={sig()} {...props} />;
export const textareaDefault = <textarea {...props} defaultValue={sig()} />;
export const textareaBefore = <textarea defaultValue="a & b" {...props} />;
export const liveBefore = <input checked={live()} {...props} defaultChecked />;
export const liveAfter = <input defaultChecked {...props} checked={live()} />;
export const liveBetween = <input defaultValue="d" {...props} value={live()} {...rest} />;
export const liveJsx = <option {...props} selected={<b />} defaultSelected={sig()} />;
export const liveAlone = <input {...props} checked={live()} value={sig()} />;
export const selectValue = <select {...props} value={sig()} defaultValue="x" />;
export const custom = <custom-field {...props} defaultValue="Ada" value={live()} />;
export const otherDefault = <input {...props} defaultValue="v" checked={live()} />;
