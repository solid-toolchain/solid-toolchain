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
    // One derived function whose body has n roots and one source read (`${K}` n times, the
    // prelude's module `const`), called by n `const`s each read later: each call's snapshot holds
    // one root, not a copy of the body's n (opus-pr6 B1). A copy is a memmove: the counters see
    // it through what `Snapshot::clone` charges, the instructions in every per-PR cover.
    construct!(
        "stale-derived-call-roots",
        Siblings,
        Statements,
        |n| format!(
            "setS(1);\nconst f = () => `${{s()}}{}`;\n{}",
            items(n, "", |_| "${K}".to_owned()),
            items(n, "\n", |i| format!(
                "const c{i} = f();\nsetTimeout(() => helper(c{i}));"
            ))
        )
    ),
    // One `const` of n candidate calls (an import the type layer would decide), read by n
    // later uses: the candidates are asked once for every use, not once per use (opus-pr6 F1,
    // #4's form).
    construct!("stale-candidate-uses", Siblings, Statements, |n| format!(
        "const c = `{}`;\n{}",
        items(n, "", |_| "${helper()}".to_owned()),
        items(n, "\n", |i| format!("setTimeout(() => helper(c, {i}));"))
    )),
    // One derived function of n candidate calls, called by n `const`s each read later: the
    // calls share the body's candidates and one case asks them (opus-pr6 F1, #6's form).
    construct!(
        "stale-derived-candidate-calls",
        Siblings,
        Statements,
        |n| format!(
            "const f = () => `{}`;\n{}",
            items(n, "", |_| "${helper()}".to_owned()),
            items(n, "\n", |i| format!(
                "const c{i} = f();\nsetTimeout(() => helper(c{i}));"
            ))
        )
    ),
];
