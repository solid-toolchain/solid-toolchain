use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // `solid/valid-use-server`: n methods holding the directive (the pass's capture check, each
    // its method error).
    construct!("use-server-methods", Siblings, Expression, |n| format!(
        "({{ {} }})",
        items(n, ", ", |i| format!("m{i:03}() {{ \"use server\" }}"))
    )),
    // `solid/valid-use-server`: the directive's text after a statement, n times in one body
    // (the misplaced-directive walk, one server-code question per report).
    construct!("use-server-misplaced", Siblings, Statements, |n| items(
        n,
        "\n",
        |i| format!("g{i:03}();\n\"use server\";")
    )),
    // `solid/valid-use-server` and the compile: n exports along one alias chain, each traced to
    // the same function (the export trace, answered once per name).
    construct!("export-alias-chain", Siblings, ServerModule, |n| format!(
        "export async function a0() {{ return 0; }}\n{}\nexport {{ {} }};",
        items(n, "\n", |i| format!("const a{} = a{i};", i + 1)),
        items(n, ", ", |i| format!("a{}", i + 1))
    )),
];
