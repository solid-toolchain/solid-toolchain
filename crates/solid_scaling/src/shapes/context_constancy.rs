use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // One context, n providers each passing a literal constant at the key, n components each
    // returning early on a read of it: the context constancy fact is one walk of the module,
    // each answer a lookup (`solid_semantic::context_constancy`), not a pass over the
    // providers per read.
    construct!(
        "context-constancy-providers-readers",
        Siblings,
        Module,
        |n| format!(
            "import {{ createContext, useContext }} from \"solid-js\";\nconst C = createContext({{ k: false }});\n{}\nexport const App = () => <div>{}</div>;",
            items(n, "\n", |i| format!(
                "function R{i}() {{ const c = useContext(C); if (c.k) return null; return <b>{i}</b>; }}"
            )),
            items(n, "", |i| format!(
                "<C value={{{{ k: true, i: {i} }}}}><R{i} /></C>"
            ))
        )
    ),
    // One provider whose literal holds n keys, n reads of distinct keys: the literal's keys are
    // counted once, each read a lookup, not a scan of the keys.
    construct!(
        "context-constancy-wide-value",
        Siblings,
        Module,
        |n| format!(
            "import {{ createContext, useContext }} from \"solid-js\";\nconst C = createContext({{ {} }});\nfunction R() {{ const c = useContext(C); {} return <b />; }}\nexport const App = () => <C value={{{{ {} }}}}><R /></C>;",
            items(n, ", ", |i| format!("k{i}: {i}")),
            items(n, " ", |i| format!("if (c.k{i}) return null;")),
            items(n, ", ", |i| format!("k{i}: {i}"))
        )
    ),
    // n contexts, each with one provider and one reader: one walk for all of them.
    construct!("context-constancy-contexts", Siblings, Module, |n| format!(
        "import {{ createContext, useContext }} from \"solid-js\";\n{}\n{}\nexport const App = () => <div>{}</div>;",
        items(n, "\n", |i| format!(
            "const C{i} = createContext({{ k: false }});"
        )),
        items(n, "\n", |i| format!(
            "function R{i}() {{ const c = useContext(C{i}); if (c.k) return null; return <b>{i}</b>; }}"
        )),
        items(n, "", |i| format!(
            "<C{i} value={{{{ k: true }}}}><R{i} /></C{i}>"
        ))
    )),
    // n `const` aliases of one holder, each read: each alias resolved once (kept), at most
    // `MAX_ALIASES` steps, not the chain again per alias.
    construct!("context-constancy-aliases", Siblings, Module, |n| format!(
        "import {{ createContext, useContext }} from \"solid-js\";\nconst C = createContext({{ k: false }});\nfunction R() {{ const a0 = useContext(C); {} {} return <b />; }}\nexport const App = () => <C value={{{{ k: true }}}}><R /></C>;",
        items(n, " ", |i| format!("const a{} = a{i};", i + 1)),
        items(n, " ", |i| format!("if (a{i}.k) return null;"))
    )),
];
