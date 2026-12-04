use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // One async memo that awaits, then reads a source n times: each read is decided once,
    // against the code before the `await` walked once (a copy or a walk of it per read would
    // cost n × n).
    construct!("after-await-reads", References, Statements, |n| format!(
        "setS(1);\nconst m = createMemo(async () => {{\nconst r = await helper(K);\nreturn [{}];\n}});",
        items(n, ", ", |i| format!("s() + {i}"))
    )),
    // n async memos, each awaiting a call that names the one before it, then reading a
    // source: each memo's code is walked once, by its own check.
    construct!("after-await-memos", Siblings, Statements, |n| format!(
        "setS(1);\nconst m0 = K;\n{}",
        items(n, "\n", |i| format!(
            "const m{} = createMemo(async () => {{\nawait helper(m{i});\nreturn s() + {i};\n}});",
            i + 1
        ))
    )),
];
