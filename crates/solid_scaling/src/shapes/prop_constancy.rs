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
    // n local components, each rendered in a keyed `<For>` with its item and a literal of it
    // passed plain (#145), each reading them once: whether a value is plain is a lookup in the
    // JSX facts, and the props-written guard is asked once per component.
    construct!("prop-constancy-plain", Siblings, Module, |n| format!(
        "import {{ For }} from \"solid-js\";\n{}\nexport const App = (p) => <div>{}</div>;",
        items(n, "\n", |i| format!(
            "function C{i}(props) {{ const t = props.t; const w = props.w; return <b>{{t}}{{w}}</b>; }}"
        )),
        items(n, "", |i| format!(
            "<For each={{p.rows}}>{{(row) => <C{i} t={{row}} w={{[row, \"{i}\"]}} />}}</For>"
        ))
    )),
    // n `function` components destructuring their parameter and reading `arguments`, each
    // rendered with a getter (opus-pr151 S1): every pattern reported, each asking whether its
    // function reads `arguments` from the module's set (`CheckCx::reads_arguments`, one pass),
    // not by climbing every `arguments` reference of the module.
    construct!("prop-constancy-arguments", Siblings, Module, |n| format!(
        "{}\nexport const App = (p) => <div>{}</div>;",
        items(n, "\n", |i| format!(
            "function C{i}({{ a }}) {{ return <b>{{a}}{{arguments.length}}</b>; }}"
        )),
        items(n, "", |i| format!("<C{i} a={{p.a}} />"))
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
    // One `merge` whose defaults literal holds n keys, each read once (opus-pr121 B2): the
    // literal's keys are indexed once per `merge`, each read a lookup, not a scan of the keys.
    construct!(
        "prop-constancy-wide-defaults",
        Siblings,
        Module,
        |n| format!(
            "import {{ merge }} from \"solid-js\";\nfunction C(props) {{ const m = merge({{ {} }}, props); {} return <b>{}</b>; }}\nexport const App = () => <C k0=\"a\" />;",
            items(n, ", ", |i| format!("k{i}: {i}")),
            items(n, " ", |i| format!("const x{i} = m.k{i};")),
            items(n, "", |i| format!("{{x{i}}}"))
        )
    ),
    // `merge(props, props, …)` with n arguments, n keys read: the props arguments are
    // deduplicated once per `merge`, not pushed again for every read.
    construct!(
        "prop-constancy-wide-arguments",
        Siblings,
        Module,
        |n| format!(
            "import {{ merge }} from \"solid-js\";\nfunction C(props) {{ const m = merge({}); {} return <b>{}</b>; }}\nexport const App = () => <C k0=\"a\" />;",
            items(n, ", ", |_| "props".to_owned()),
            items(n, " ", |i| format!("const x{i} = m.k{i};")),
            items(n, "", |i| format!("{{x{i}}}"))
        )
    ),
    // audit 3 FP-3: one component called directly n times with an object literal of constants,
    // and one mapped over a `const` array of n rows n times (`ROWS.map(Row)`): each binding's
    // uses are scanned once (`solid_semantic::prop_constancy`), each answer a lookup.
    construct!("prop-constancy-calls", Siblings, Module, |n| format!(
        "function Card(props) {{ const t = props.t; return <b>{{t}}</b>; }}\nconst ROWS = [{}];\nfunction Row(item) {{ const l = item.l; return <li>{{l}}</li>; }}\nexport const App = () => <div>{}</div>;",
        items(n, ", ", |i| format!("{{ l: \"{i}\" }}")),
        items(n, "", |i| format!(
            "{{Card({{ t: \"{i}\", k{i}: 1 }})}}{{ROWS.map(Row)}}"
        ))
    )),
    // audit 3 FP-4: n functions of one `const` object, each rendered by a member tag passing a
    // constant, and one component given n spreads of a `const` object of n constants: each
    // object's uses scanned once, each spread's keys added once per component.
    construct!("prop-constancy-members", Siblings, Module, |n| format!(
        "const ui = {{ {} }};\nconst shared = {{ {} }};\nfunction C(props) {{ const t = props.k0; return <u>{{t}}</u>; }}\nexport const App = () => <div>{}</div>;",
        items(n, ", ", |i| format!(
            "K{i}: (p) => {{ const s = p.s; return <b>{{s}}</b>; }}"
        )),
        items(n, ", ", |i| format!("k{i}: \"{i}\"")),
        items(n, "", |i| format!(
            "<ui.K{i} s={{{i}}} /><C {{...shared}} />"
        ))
    )),
    // Research C1, #207: n components each calling two methods of its props (`props.f()`,
    // `props.g()`), every tag passing an inert arrow and a frozen literal's method of n
    // (`g={o.mI}`): each method call asks `PropConstancy::inert_method` (a lookup), the frozen
    // literal is read once in the second walk, each member's key a lookup there.
    construct!("prop-constancy-methods", Siblings, Module, |n| format!(
        "const o = Object.freeze({{ {} }});\n{}\nexport const App = () => <div>{}</div>;",
        items(n, ", ", |i| format!("m{i}() {{ return {i}; }}")),
        items(n, "\n", |i| format!(
            "function C{i}(props) {{ props.f(); if (props.g()) return null; return <b>{{props.n}}</b>; }}"
        )),
        items(n, "", |i| format!(
            "<C{i} f={{() => {i}}} g={{o.m{i}}} n={{1}} />"
        ))
    )),
];
