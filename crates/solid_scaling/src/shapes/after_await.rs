use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // One async memo that awaits, then reads a signal the body creates n times: each read is
    // decided once, against the code before the `await` walked once, the signal's writes
    // counted once (a copy or a walk of either per read would cost n × n).
    construct!("after-await-reads", References, Statements, |n| format!(
        "const [l, setL] = createSignal(1);\nconst b = <button onClick={{() => setL(2)}} />;\nconst m = createMemo(async () => {{\nawait null;\nreturn [{}];\n}});",
        items(n, ", ", |i| format!("l() + {i}"))
    )),
    // n async memos, each awaiting, then reading a signal the body creates: each memo's code
    // is walked once, by its own check; the body's signals are found, and their writes
    // counted, once for all of them.
    construct!("after-await-memos", Siblings, Statements, |n| format!(
        "const [l, setL] = createSignal(1);\nconst b = <button onClick={{() => setL(2)}} />;\n{}",
        items(n, "\n", |i| format!(
            "const m{} = createMemo(async () => {{\nawait null;\nreturn l() + {i};\n}});",
            i + 1
        ))
    )),
];
