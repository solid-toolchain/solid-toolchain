// `__proto__` props (#55), in every mode: each is an own prop written `["__proto__"]: value`, the
// last one winning, never the props object's prototype; two `__proto__: value` entries in one
// object literal would be a SyntaxError. Components (static, getter, string, beside a spread),
// a spread element's object, and an element's attribute.
declare const C: any, a: any, b: any, rest: any, sig: () => any;
export const one = <C __proto__={a} />;
export const two = <C __proto__={a} __proto__={b} />;
export const text = <C __proto__="x" __proto__="y" />;
export const mixed = <C __proto__={a} title="t" __proto__={b} />;
export const spread = <C __proto__={a} {...rest} __proto__={b} />;
export const getters = <C __proto__={sig()} __proto__={sig()} />;
export const getterAndValue = <C __proto__={sig()} __proto__={b} />;
export const children = <C __proto__={a} __proto__={b}>x</C>;
export const element = <div __proto__={a} __proto__={b} />;
export const elementSpread = <div {...rest} __proto__={a} __proto__={b} />;
export const nested = () => <C __proto__={a} __proto__={b}><C __proto__={sig()} __proto__={b} /></C>;
