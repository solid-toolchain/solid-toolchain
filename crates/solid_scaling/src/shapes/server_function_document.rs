use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // `solid/no-browser-globals-in-server-function`: many server functions, each with
    // `document` reads the rule reports, guards out (`typeof`, request data) or leaves to
    // nested code (a callback, a `try`): one walk of the module for the pass's sites, the mode
    // facts asked per candidate (computed once, then a binary search).
    construct!("server-function-document-reads", Siblings, Unchecked, |n| {
        items(n, "\n", |i| {
            format!(
                "export async function f{i}(x) {{ \"use server\"; const t = document.title; if (typeof document !== \"undefined\") document.body; if (x) return [x].map(() => document.title); try {{ document.cookie = x; }} catch {{}} return t + {i}; }}"
            )
        })
    }),
    // One server function whose `document` reads sit under n nested folded conditions (below
    // the depth gate: every read's reach is decided; past it: the rule's gate): an `&&` chain,
    // a read at every level, which nests no scope (nested blocks would measure oxc's
    // resolution of a global from each depth, the pinned debt 4).
    construct!(
        "server-function-document-deep",
        Nesting,
        Unchecked,
        |n| format!(
            "export async function f(x) {{ \"use server\";\nreturn {};\n}}",
            nest(n, "!false && (document.title, ", "document.body", ")")
        )
    ),
    // #88: one server function whose `document` read follows n statements the normal-completion
    // walk proves (`solid_semantic::completion`): declarations of plain identifiers, each
    // reading the one before and a parameter, in literals. One walk from the body's start, one
    // hash-set lookup per identifier.
    construct!(
        "server-function-proven-prefix",
        Siblings,
        Unchecked,
        |n| format!(
            "export async function f(x) {{ \"use server\";\nconst a0 = x;\n{}\nreturn document.title;\n}}",
            items(n, "\n", |i| format!(
                "const a{} = [a{i}, {{ k: x }}];",
                i + 1
            ))
        )
    ),
];
