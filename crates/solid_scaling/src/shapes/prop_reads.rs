use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // M6 P3b: n tags of one local component reading four props, each tag passing getters that
    // call a local function; the memo's write is a report of a rule filtered on `executes`, so
    // the check asks the fact. The component's own steps are proven once (its reads left to
    // the tag), each tag judges its own attributes only: n tags × m reads costs n·m, not n·body.
    construct!("prop-reads-tags", Siblings, Module, |n| format!(
        "function one() {{ return 1; }}\nfunction R(props) {{ props.a; props.b; props.c; props.d; return null; }}\nexport const App = () => <div>{}<p /></div>;\nexport const m = createMemo(() => {{ setS(1); return 1; }});",
        items(n, "", |i| format!(
            "<R a={{one()}} b={{one()}} c={{{i}}} />"
        ))
    )),
    // One component reading n props, one tag passing them all (dynamic getters): m reads.
    construct!("prop-reads-keys", Siblings, Module, |n| format!(
        "function one() {{ return 1; }}\nfunction R(props) {{ {} return null; }}\nexport const App = () => <div><R {} /><p /></div>;\nexport const m = createMemo(() => {{ setS(1); return 1; }});",
        items(n, " ", |i| format!("props.k{i};")),
        items(n, " ", |i| format!("k{i}={{one()}}"))
    )),
    // n / 8 components each destructuring 8 props, each rendered by 8 tags passing 2 of them
    // (the rest absent): n tags × 8 reads.
    construct!("prop-reads-grid", Siblings, Module, |n| {
        let components = (n / 8).max(1);
        format!(
            "function one() {{ return 1; }}\n{}\nexport const App = () => <div>{}<p /></div>;\nexport const m = createMemo(() => {{ setS(1); return 1; }});",
            items(components, "\n", |c| format!(
                "function D{c}({{ {} }}) {{ return null; }}",
                items(8, ", ", |k| format!("k{k}"))
            )),
            items(components * 8, "", |i| format!(
                "<D{} k0={{one()}} k1={{{i}}} />",
                i / 8
            ))
        )
    }),
];
