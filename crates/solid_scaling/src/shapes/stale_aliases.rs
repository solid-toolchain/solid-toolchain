use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // A component whose `merge` hides n keys, then a chain of n aliases of its result, each
    // read once and read later: every alias shares the object's hidden keys (an alias copying
    // them would cost n × n).
    construct!("stale-alias-chain", Siblings, Module, |n| format!(
        "import {{ merge }} from \"solid-js\";\nexport function C(props) {{\nconst p0 = merge(props, {{ {} }});\n{}\nreturn <div />;\n}}",
        items(n, ", ", |i| format!("k{i}: {i}")),
        items(n, "\n", |i| format!(
            "const p{} = p{i};\nconst v{i} = p{}.x;\nsetTimeout(() => helper(v{i}));",
            i + 1,
            i + 1
        ))
    )),
    // n `let`s no reference writes, each read once and read later; one `let` of the same shape
    // written: each binding's writes are scanned once.
    construct!("stale-unwritten-lets", Siblings, Statements, |n| format!(
        "setS(1);\n{}",
        items(n, "\n", |i| format!(
            "let c{i} = s() + {i};\nsetTimeout(() => helper(c{i}));{}",
            if i == 0 {
                format!("\nc{i} = 0;")
            } else {
                String::new()
            }
        ))
    )),
];
