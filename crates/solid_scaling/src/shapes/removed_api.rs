use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // `solid/removed-api`: 1.x names in one declaration and one per declaration (each a gated
    // case with its imported token; the rename's fix), 1.x subpaths (one module question each),
    // and removed attribute forms, on one element and across elements (the render facts'
    // verdicts read once per element and mode).
    // Each binding is used (an exported list): the rule reports a name only where the module
    // keeps a use of it (import retention, one walk and one propagation over the references).
    construct!("removed-names", Siblings, Unchecked, |n| format!(
        "import {{ {} }} from \"solid-js\";\nexport const used = [{}];",
        items(n, ", ", |i| format!(
            "createResource as c{i}, equalFn as e{i}"
        )),
        items(n, ", ", |i| format!("c{i}, e{i}"))
    )),
    construct!("removed-declarations", Siblings, Unchecked, |n| format!(
        "{}\nexport const used = [{}];",
        items(n, "\n", |i| format!(
            "import {{ onMount as m{i}, equalFn as e{i} }} from \"solid-js\";"
        )),
        items(n, ", ", |i| format!("m{i}, e{i}"))
    )),
    // The same names with no use at all, and with uses the module shows unused (a declarator
    // nothing reads, a function nothing calls): retention alone, nothing asked of the host.
    construct!("removed-names-unkept", Siblings, Unchecked, |n| format!(
        "import {{ {} }} from \"solid-js\";\n{}",
        items(n, ", ", |i| format!(
            "createResource as c{i}, equalFn as e{i}"
        )),
        items(n, "\n", |i| format!(
            "const k{i} = c{i};\nfunction f{i}() {{ return e{i}(k{i}, f{i}); }}"
        ))
    )),
    construct!("removed-modules", Siblings, Unchecked, |n| items(
        n,
        "\n",
        |i| format!("import {{ render as r{i} }} from \"solid-js/web\";")
    )),
    // On components (a native element's is refused by every web compile:
    // `removed-native-attributes` below): the rule leaves a component's props alone, so these
    // measure that nothing is planned for them. The reports' own cost is `solid_check`'s
    // `tests/removed_api.rs` (`removed_api_scales`).
    construct!("removed-attributes", Siblings, Unchecked, |n| format!(
        "export const v = <Comp {}>x</Comp>;",
        items(n, " ", |i| format!("attr:a{i}=\"x\" on:e{i}={{() => {i}}}"))
    )),
    // On a native element whose tag grows with its removed forms (32 bytes per form: 8 KiB at
    // 4n): each verdict once held its own copy of the tag (sol-pr32 4), n × t bytes that no
    // exact meter saw (a copy is one allocation). The facts now keep one copy per element and
    // charge its bytes (`solid_plan::effective`'s `copied_tag`), which the `verdict-tag-copy`
    // mutant shows on this shape. Every web compile refuses it (`tests/shapes.rs`,
    // `REFUSED_BY_WEB_COMPILES`): the check workload is what it is for.
    construct!("removed-native-attributes", Siblings, Unchecked, |n| {
        let tag = format!("x-{}", "y".repeat(32 * n));
        format!(
            "export const v = <{tag} {}></{tag}>;",
            items(n, " ", |i| format!("attr:a{i}=\"x\""))
        )
    }),
    construct!("removed-elements", Siblings, Unchecked, |n| format!(
        "export const v = <main>{}</main>;",
        items(n, "", |i| format!(
            "<Comp classList={{{{ a{i}: s() }}}} use:d{i} />"
        ))
    )),
];
