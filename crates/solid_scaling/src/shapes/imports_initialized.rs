use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // Whether an import's binding is initialized where a module reads it (research F1,
    // `solid_project::query::ConstantQuery::initialized`): each module of a chain reads the next
    // one's default export at its top level, then calls a single-argument effect, whose rule
    // asks whether the call runs, so whether the read completes: whether the module is in no
    // import cycle over a complete closure, the rest of the chain. JavaScript modules
    // (TypeScript checks a `.ts` one for the rule). The check workload loads them one at a
    // time, the chain's end first: each ask walks only what the earlier ones did not close,
    // and each edit asks again only the modules that reach the one it changed. An ask that
    // walked its whole closure afresh, or an edit that asked every module asking one again,
    // was quadratic. Default exports and distinct local names: a compile sees one module, and
    // oxc's module record pairs every named export with every import
    // (`ModuleRecordBuilder::resolve_export_entries`), quadratic at these sizes.
    construct!("imports-initialized-chain", Siblings, Graph, |n| format!(
        "import c from \"./g0.js\";\nexport const view = c;{}{FILE}/src/g{n}.js\nexport default {{}};",
        items(n, "", |i| format!(
            "{FILE}/src/g{i}.js\nimport {{ createEffect as e{i} }} from \"solid-js\";\nimport c{i} from \"./g{}.js\";\nconst v{i} = c{i};\ne{i}(() => v{i});\nexport default {{ v{i} }};",
            i + 1
        ))
    )),
    // The same question from `n` modules about one hub they all import, the checked module
    // importing each of them.
    construct!("imports-initialized-hub", Siblings, Graph, |n| format!(
        "{}{}{FILE}/src/hub.js\nexport const H = {{}};",
        items(n, "", |i| format!("import \"./h{i}.js\";\n")),
        items(n, "", |i| format!(
            "{FILE}/src/h{i}.js\nimport {{ createEffect as e{i} }} from \"solid-js\";\nimport {{ H as hub{i} }} from \"./hub.js\";\nconst v{i} = hub{i};\ne{i}(() => v{i});"
        ))
    )),
];
