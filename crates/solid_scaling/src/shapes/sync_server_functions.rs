use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // `solid/require-async-server-function`: many non-`async` server functions, each with
    // `return`s the rule proves never a Promise, one it cannot, and nested functions whose
    // `return`s are not the site's: one walk of the module for the pass's sites.
    construct!("sync-server-functions", Siblings, Module, |n| items(
        n,
        "\n",
        |i| format!(
            "export function ss{i}(x: number) {{ \"use server\"; const g = () => Promise.resolve(x); if (x) return x > {i} ? [x] : {{ a: {i} }}; return `${{x}}` || null; }}\nexport const sp{i} = (x: number) => {{ \"use server\"; if (x) return 1; return Promise.resolve(x); }};"
        )
    )),
    // One non-`async` server function returning n nested conditionals (the rule's worklist;
    // past the depth gate, the rule's gate).
    construct!(
        "sync-server-function-deep-return",
        Nesting,
        Module,
        |n| format!(
            "export function sd(x: number) {{ \"use server\";\nreturn {};\n}}",
            nest(n, "x ? 1 : (", "null", ")")
        )
    ),
];
