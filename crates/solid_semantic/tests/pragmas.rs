use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::pragmas::{ts_check, type_checked};

/// `(pragma, checked)` for `source` in a file named `name`.
fn read(name: &str, source: &str) -> (Option<bool>, bool) {
    let allocator = Allocator::default();
    let document = Document::new(source, name);
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    (
        ts_check(&module.program),
        type_checked(&module.program, false),
    )
}

const VIEW: &str = "export const a = <div onclick={() => {}} />;\n";

#[test]
fn line_pragmas_before_the_first_token() {
    assert_eq!(read("a.tsx", VIEW), (None, true));
    assert_eq!(read("a.jsx", VIEW), (None, false));
    assert_eq!(
        read("a.tsx", &format!("// @ts-nocheck\n{VIEW}")),
        (Some(false), false)
    );
    assert_eq!(
        read("a.jsx", &format!("// @ts-check\n{VIEW}")),
        (Some(true), true)
    );
    // `///`, no space, a reason after the name, any case.
    assert_eq!(
        read("a.jsx", &format!("///@ts-check\n{VIEW}")),
        (Some(true), true)
    );
    assert_eq!(
        read("a.tsx", &format!("// @TS-NoCheck: legacy\n{VIEW}")),
        (Some(false), false)
    );
    // After a `#!` line.
    assert_eq!(
        read(
            "a.jsx",
            &format!("#!/usr/bin/env node\n// @ts-check\n{VIEW}")
        ),
        (Some(true), true)
    );
    // A longer name is another pragma.
    assert_eq!(
        read("a.jsx", &format!("// @ts-checked\n{VIEW}")),
        (None, false)
    );
}

/// The three forms TypeScript ignores or reads otherwise (review of PR #14, confirmed with tsc):
/// each was taken as unchecked, and the rules reported TypeScript's own errors.
#[test]
fn pragmas_typescript_does_not_read_as_written() {
    // A block comment is not a pragma.
    assert_eq!(
        read("a.tsx", &format!("/* @ts-nocheck */\n{VIEW}")),
        (None, true)
    );
    assert_eq!(
        read("a.jsx", &format!("/* @ts-check */\n{VIEW}")),
        (None, false)
    );
    assert_eq!(
        read("a.tsx", &format!("/** @ts-nocheck */\n{VIEW}")),
        (None, true)
    );
    // A directive is the first token: a comment after it is not read.
    assert_eq!(
        read("a.tsx", &format!("\"use client\";\n// @ts-nocheck\n{VIEW}")),
        (None, true)
    );
    // The last pragma wins.
    assert_eq!(
        read("a.tsx", &format!("// @ts-nocheck\n// @ts-check\n{VIEW}")),
        (Some(true), true)
    );
    assert_eq!(
        read("a.jsx", &format!("// @ts-check\n// @ts-nocheck\n{VIEW}")),
        (Some(false), false)
    );
    // After the first statement, nothing is read.
    assert_eq!(
        read("a.tsx", &format!("{VIEW}// @ts-nocheck\n")),
        (None, true)
    );
}

/// Whether TypeScript 6.0.3 (`tsc --strict`) checks a file starting with each header: as `.ts`,
/// as `.js` without `checkJs`, as `.js` with it (an ill-typed line after the header: checked
/// when tsc reports it). Recorded from tsc's output.
const TSC: &[(&str, bool, bool, bool)] = &[
    ("", true, false, true),
    ("// @ts-nocheck\n", false, false, false),
    ("// @ts-check\n", true, true, true),
    ("// @ts-nocheck\n// @ts-check\n", true, true, true),
    ("// @ts-check\n// @ts-nocheck\n", false, false, false),
    ("/* @ts-nocheck */\n", true, false, true),
    ("/* @ts-check */\n", true, false, true),
    ("/** @ts-nocheck */\n", true, false, true),
    ("// @TS-NoCheck\n", false, false, false),
    ("// @TS-CHECK\n", true, true, true),
    ("/// @ts-nocheck\n", false, false, false),
    ("///@ts-check\n", true, true, true),
    ("// @ts-nocheck-reason\n", true, false, true),
    ("// @ts-check-reason\n", true, false, true),
    ("// @ts-nocheck: legacy\n", false, false, false),
    ("// @ts-nocheck legacy\n", false, false, false),
    ("\"use strict\";\n// @ts-nocheck\n", true, false, true),
    ("\"use client\";\n// @ts-check\n", true, false, true),
    ("#!/usr/bin/env node\n// @ts-nocheck\n", false, false, false),
    ("#!/usr/bin/env node\n// @ts-check\n", true, true, true),
    ("//@ts-nocheck\n", false, false, false),
    ("export {};\n// @ts-nocheck\n", true, false, true),
];

#[test]
fn agrees_with_tsc() {
    for &(header, ts, js, check_js) in TSC {
        for (name, checks_js, expected) in [
            ("a.ts", false, ts),
            ("a.js", false, js),
            ("a.js", true, check_js),
        ] {
            let source = format!("{header}export const x = 1;\n");
            let allocator = Allocator::default();
            let document = Document::new(&source, name);
            let module = solid_syntax::parse(&allocator, &document).unwrap();
            assert_eq!(
                type_checked(&module.program, checks_js),
                expected,
                "{header:?} as {name}, checkJs {checks_js}"
            );
        }
    }
}
