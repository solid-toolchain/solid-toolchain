use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // A chain of n `const` aliases, each naming the one before (`const p1 = p0`), interleaved
    // with n `const`s one handler reads (#106): the origins fact decides each alias's array
    // origin once, not by following the chain again from every alias. The handler is an object
    // literal spread's, which `solid/event-handlers` reads (with the origins) in a checked file
    // too: the check workload's module is a `.tsx`.
    construct!("alias-chain-captures", Siblings, Statements, |n| format!(
        "const p0 = {{}};\n{}\nconst e = <button {{...{{ onClick: () => helper({}) }}}} />;",
        items(n, "\n", |i| format!(
            "const p{} = p{i};\nconst v{i} = helper.x{i};",
            i + 1
        )),
        items(n, ", ", |i| format!("v{i}"))
    )),
];
