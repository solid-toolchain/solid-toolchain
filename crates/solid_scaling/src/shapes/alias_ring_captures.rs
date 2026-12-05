use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // A tail of n + 1 `const` aliases (`const t1 = t0`) leading into a ring of n + 1 (`const r1
    // = r0`, closed by `const r0 = rn`), interleaved with n `const`s one handler reads (#111):
    // the cycle path of the origins fact's array chase. Each alias is decided once, a ring
    // binding as soon as its chain comes back to itself, not by walking the tail and the whole
    // ring again from every alias. The handler is `alias-chain-captures`'s, which
    // `solid/event-handlers` reads (with the origins) in a checked file too.
    construct!("alias-ring-captures", Siblings, Statements, |n| format!(
        "const r0 = r{n};\nconst t0 = r0;\n{}\nconst e = <button {{...{{ onClick: () => helper({}) }}}} />;",
        items(n, "\n", |i| format!(
            "const r{} = r{i};\nconst t{} = t{i};\nconst v{i} = helper.x{i};",
            i + 1,
            i + 1
        )),
        items(n, ", ", |i| format!("v{i}"))
    )),
];
