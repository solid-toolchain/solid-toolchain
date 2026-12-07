use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // M14 W-b: one local wrapper inserting its `props.children` in a template of n / 8 other
    // parts, rendered by n / 8 exported components, one tag each (a tag after another that
    // reads its props is not followed). Each tag's wake asks whether the wrapper's template
    // is proven (fact M6, P1): judged once on no chain and kept, not once per tag (the memo's
    // write is a report of a rule filtered on `executes`, so the check asks the fact).
    construct!("wake-inserts-one-template", Siblings, Module, |n| {
        let size = n / 8;
        format!(
            "function W(props) {{ return <div>{}{{props.children}}</div>; }}\n{}\nexport const m = createMemo(() => {{ setS(1); return 1; }});",
            items(size, "", |i| format!("<b title={{\"t{i}\"}}>{{{i}}}</b>")),
            items(size, "\n", |i| format!(
                "export function A{i}() {{ return <W><p /></W>; }}"
            ))
        )
    }),
];
