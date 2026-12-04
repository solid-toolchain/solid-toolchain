use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // Expected functions (`solid/reactivity`): many primitives given a value where they take
    // a function, each a separate call of the call graph's primitive table.
    construct!("expected-functions", Siblings, Statements, |n| format!(
        "setS(1);\n{}",
        items(n, "\n", |i| format!(
            "const v{i} = createMemo(s() * {i});\ncreateEffect(s() > {i}, () => helper({i}));"
        ))
    )),
];
