use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // n functions under the keys of one `const` object, each rendered by a member tag and called
    // as a method: each use is matched to its key once (a table per object), not by a scan of
    // the object's keys per use (`solid_semantic::calls::FunctionUse`).
    construct!("function-uses-object-keys", Siblings, Module, |n| format!(
        "const rows = {{ {} }};\nexport const App = () => <ul>{}</ul>;\n{}",
        items(n, ", ", |i| format!("k{i}: (p) => <i>{{p.v}}</i>")),
        items(n, "", |i| format!("<rows.k{i} v={{s()}} />")),
        items(n, "\n", |i| format!("rows.k{i}({{ v: {i} }});"))
    )),
    // One key written n times, read n times: the repeated key is found once per object.
    construct!(
        "function-uses-repeated-keys",
        Siblings,
        Module,
        |n| format!(
            "const rows = {{ {} }};\nexport const App = () => <ul>{}</ul>;",
            items(n, ", ", |i| format!("k: (p) => <i>{{p.v + {i}}}</i>")),
            items(n, "", |_| "<rows.k v={s()} />".to_owned())
        )
    ),
    // One function called n times with fresh literals and mapped n times: each use is
    // classified once.
    construct!(
        "function-uses-calls-and-rows",
        Siblings,
        Module,
        |n| format!(
            "function Row({{ v }}) {{ return <i>{{v}}</i>; }}\n{}\nexport const App = () => <ul>{}</ul>;",
            items(n, "\n", |i| format!(
                "export const r{i} = Row({{ v: {i}, w: \"{i}\" }});"
            )),
            items(n, "", |_| "<For each={[s()]}>{Row}</For>{[s()].map(Row)}"
                .to_owned())
        )
    ),
];
