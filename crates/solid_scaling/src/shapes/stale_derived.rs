use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // One derived function whose body reads n times (a flat template: no nesting for the depth
    // gate), called by n `const`s each read later: the body is decided once, not once per call.
    construct!("stale-derived-calls", Siblings, Statements, |n| format!(
        "setS(1);\nconst f = () => `{}`;\n{}",
        items(n, "", |i| format!("${{s() * {i}}}")),
        items(n, "\n", |i| format!(
            "const c{i} = f();\nsetTimeout(() => helper(c{i}));"
        ))
    )),
    // n derived functions, each called once and read later.
    construct!(
        "stale-derived-functions",
        Siblings,
        Statements,
        |n| format!(
            "setS(1);\n{}",
            items(n, "\n", |i| format!(
                "const f{i} = () => s() + {i};\nconst c{i} = f{i}();\nsetTimeout(() => helper(c{i}));"
            ))
        )
    ),
];
