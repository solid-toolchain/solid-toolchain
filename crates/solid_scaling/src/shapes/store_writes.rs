use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // `solid/no-store-mutation-outside-setter`: one store written in many native handlers (each
    // write form, a draft write and a write in a nested callback beside them; handlers are not
    // reported), and many stores, each written in its own timer callback and handler: one walk
    // of the module, and a binary search and constant-time lookups per write.
    construct!("store-writes-handlers", Siblings, Unchecked, |n| format!(
        "import {{ createStore }} from \"solid-js\";\nconst [state, setState] = createStore({{ count: 0, flag: true, list: [] }});\nexport const App = () => <>{}</>;",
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
    // Review B5: one flat seed of n primitive keys, and n module-body writes of each form
    // (`=`, `++`, `+=`, `||=`, a deeper path's `=`): one index of the seed's keys
    // (`no_store_mutation_outside_setter::plain_keys`, `completes::seed_keys`), not a scan of
    // the key list per property, and one count of the store's references.
    construct!("store-writes-flat-seed", Siblings, Unchecked, |n| format!(
        "import {{ createStore }} from \"solid-js\";\nconst [store] = createStore({{ {}, nested: {{ {} }} }});\n{}\nexport const App = () => <p />;",
        items(n, ", ", |i| format!("k{i}: {}", if i % 2 == 0 { "0" } else { "false" })),
        items(n, ", ", |i| format!("d{i}: 0")),
        items(n, "\n", |i| match i % 5 {
            0 => format!("store.k{i} = 1;"),
            1 => format!("store.k{i} ||= true;"),
            2 => format!("store.k{i}++;"),
            3 => format!("store.k{i} += 1;"),
            _ => format!("store.nested.d{i} = 1;"),
        })
    )),
];
