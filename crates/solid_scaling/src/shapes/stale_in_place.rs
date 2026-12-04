use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // n functions called in place (IIFEs), each holding a `const` read once and read later:
    // each block's statements are read once, where its call is, through the worklist.
    construct!("stale-in-place-blocks", Siblings, Statements, |n| format!(
        "setS(1);\n{}",
        items(n, "\n", |i| format!(
            "const t{i} = (() => {{ const c{i} = s() + {i}; setTimeout(() => helper(c{i})); return {i}; }})();"
        ))
    )),
    // One derived function whose body has n roots and one source read (`${K}` n times), whose
    // call n `const`s hold through `(() => f())()`, each read later: each holds one root, not a
    // copy of the body's n (the per-use copy opus-pr6 B1 found, through the value form).
    construct!(
        "stale-in-place-call-roots",
        Siblings,
        Statements,
        |n| format!(
            "setS(1);\nconst f = () => `${{s()}}{}`;\n{}",
            items(n, "", |_| "${K}".to_owned()),
            items(n, "\n", |i| format!(
                "const c{i} = (() => f())();\nsetTimeout(() => helper(c{i}));"
            ))
        )
    ),
];
