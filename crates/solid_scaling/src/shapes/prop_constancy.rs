use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // n local components, each rendered by one tag passing constants, each reading its props
    // once three ways (a `const`, an early return, a destructured parameter in a sibling): the
    // per-prop constancy fact is one walk of the module, each answer a lookup
    // (`solid_semantic::prop_constancy`), not a walk per component.
    construct!("prop-constancy-components", Siblings, Module, |n| format!(
        "{}\nexport const App = () => <div>{}</div>;",
        items(n, "\n", |i| format!(
            "function C{i}(props) {{ const t = props.t; if (props.h) return null; return <b>{{t}}</b>; }}\nfunction D{i}({{ t }}) {{ return <i>{{t}}</i>; }}"
        )),
        items(n, "", |i| format!(
            "<C{i} t=\"{i}\" h={{false}} /><D{i} t={{K}} />"
        ))
    )),
    // One component rendered by n tags, each passing a constant and text children: one pass
    // over the tags, not one per question.
    construct!("prop-constancy-tags", Siblings, Module, |n| format!(
        "function C(props) {{ const t = props.t; const c = props.children === \"x\"; if (c) return null; return <b>{{t}}</b>; }}\nexport const App = () => <div>{}</div>;",
        items(n, "", |i| format!("<C t=\"{i}\">x</C>"))
    )),
    // One component with n props: n `const`s read once, each asked about its key, one tag
    // passing n constants: each key's answer a lookup, not a scan of the tag's attributes.
    construct!("prop-constancy-props", Siblings, Module, |n| format!(
        "function C(props) {{ {} return <b>{}</b>; }}\nexport const App = () => <C {} />;",
        items(n, " ", |i| format!("const p{i} = props.p{i};")),
        items(n, "", |i| format!("{{p{i}}}")),
        items(n, " ", |i| format!("p{i}=\"{i}\""))
    )),
    // n `merge`s chained over the props object, n `const`s reading the last one: each answer
    // follows at most `PROPS_STEPS` objects (`Captures::props_constant`), not the whole chain.
    construct!("prop-constancy-merge-chain", Siblings, Module, |n| format!(
        "import {{ merge }} from \"solid-js\";\nfunction C(props) {{ const m0 = merge({{ a: 1 }}, props); {} {} return <b>{}</b>; }}\nexport const App = () => <C a=\"x\" />;",
        items(n, " ", |i| format!(
            "const m{} = merge({{ a: 1 }}, m{i});",
            i + 1
        )),
        items(n, " ", |i| format!("const v{i} = m{n}.a;")),
        items(n, "", |i| format!("{{v{i}}}"))
    )),
];
