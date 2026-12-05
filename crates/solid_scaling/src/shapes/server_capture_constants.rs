use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // `solid/no-invalid-server-capture` in a module that imports a constant the project proves
    // (`./flag`'s `ON`, D8's `const` line; #167, #169): the module's mode facts fold it, the
    // pass's do not, so the capture check walks the mode facts a second time, from the module
    // alone (`CheckCx::pass_modes`). Many server functions, each with a capture under a guard
    // on the constant (the pass's error: it does not fold `ON`) and a capture the pass proves
    // dead (`if (false)`), so the check asks the second walk's answers at every function. A
    // compile sees one module, `ON` an unknown import.
    construct!(
        "server-capture-imported-constant",
        Siblings,
        Graph,
        |n| format!(
            "import {{ ON }} from \"./flag\";\n{}{FILE}/src/flag.ts\nexport const ON = true;",
            items(n, "\n", |i| format!(
                "export function outer{i}(x) {{ return async () => {{ \"use server\"; if (false) return x; if (ON) return {i}; return x; }}; }}"
            ))
        )
    ),
];
