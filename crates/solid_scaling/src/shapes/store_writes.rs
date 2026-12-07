use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // `solid/no-store-mutation-outside-setter`: one store written in many native handlers (each
    // write form, a draft write and a write in a nested callback beside them; a listener's write
    // reported where no draft can be open, ruling HI + OD), and many stores, each written in its
    // own timer callback and handler: one walk of the module, the listener path's two walks,
    // and a binary search and constant-time lookups per write and per listener.
    construct!("store-writes-handlers", Siblings, Unchecked, |n| format!(
        "import {{ createStore }} from \"solid-js\";\nconst [state, setState] = createStore({{ count: 0, flag: true, items: [] }});\nexport const App = () => <>{}</>;",
        items(n, "\n", |i| match i % 4 {
            0 => format!("<button onClick={{() => {{ state.count = {i}; state.count++; }}}} />"),
            1 => format!(
                "<button onClick={{() => {{ delete state.flag; state[\"k{i}\"] = 1; }}}} />"
            ),
            2 => format!("<button onClick={{() => setState((s) => {{ s.count = {i}; }})}} />"),
            _ => format!(
                "<button onClick={{() => [{i}].forEach(() => {{ state.count = {i}; }})}} />"
            ),
        })
    )),
    construct!(
        "store-writes-many-stores",
        Siblings,
        Unchecked,
        |n| format!(
            "import {{ createStore }} from \"solid-js\";\n{}\nexport const App = () => <>{}</>;",
            items(n, "\n", |i| format!(
                "const [s{i}, set{i}] = createStore({{ n: 0 }});\nsetTimeout(() => {{ s{i}.n = {i}; }});"
            )),
            items(n, "\n", |i| format!(
                "<button onClick={{() => {{ s{i}.n++; }}}} />"
            ))
        )
    ),
];
