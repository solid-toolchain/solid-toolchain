use oxc_allocator::Allocator;
use oxc_ast::ast::Program;
use solid_kernel::Document;
use solid_semantic::host::TypeScope;
use solid_semantic::pragmas::{ambiguous, ts_check};

/// Whether TypeScript checks the file when the host knows whether `checks_js` programs hold it.
fn type_checked(program: &Program<'_>, checks_js: bool) -> bool {
    TypeScope::of(program, TypeScope::from_option(Some(checks_js))) == TypeScope::Checked
}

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
            // A pragma spelled otherwise than canonically: unknown, whatever tsc 6 does (7 may
            // read it otherwise).
            if ambiguous(&module.program) {
                assert_eq!(
                    TypeScope::of(&module.program, TypeScope::from_option(Some(checks_js))),
                    TypeScope::Unknown,
                    "{header:?} as {name}"
                );
                continue;
            }
            assert_eq!(
                type_checked(&module.program, checks_js),
                expected,
                "{header:?} as {name}, checkJs {checks_js}"
            );
            // A host that does not know: the pragma or the dialect decides, else unknown.
            let unknown = TypeScope::of(&module.program, TypeScope::Unknown);
            let decided = ts_check(&module.program).is_some() || name.ends_with(".ts");
            assert_eq!(
                unknown,
                if decided {
                    TypeScope::from_option(Some(expected))
                } else {
                    TypeScope::Unknown
                },
                "{header:?} as {name}, checkJs unknown"
            );
        }
    }
}

/// How TypeScript 7.0.2 (`tsc --strict`) reads a file's first comment lines: the pragma as
/// `ts_check` returns it, recorded from tsc's output (`@ts-nocheck` on an ill-typed `.ts`,
/// `@ts-check` on an ill-typed `.js` without `checkJs`), for both names and every ASCII and
/// Unicode space, line separator, BOM and other character between `//` and `@`, after the name
/// and before `//` (gate 2 blocker 2: a Unicode space after `//` was read as a pragma TypeScript
/// does not read, and the rules reported TypeScript's own errors again). Headers TypeScript
/// rejects as source (a U+2028 or CR right after `//` ends the comment before the `@`) are left
/// out.
const TSC7: &[(&str, Option<bool>)] = &[
    ("//@ts-nocheck", Some(false)),
    ("// @ts-nocheck", Some(false)),
    ("// @ts-nocheck ", Some(false)),
    (" // @ts-nocheck", Some(false)),
    ("//  @ts-nocheck", Some(false)),
    ("// @ts-nocheck  ", Some(false)),
    ("  // @ts-nocheck", Some(false)),
    ("//\t@ts-nocheck", Some(false)),
    ("// @ts-nocheck\t", Some(false)),
    ("\t// @ts-nocheck", Some(false)),
    ("//\u{b}@ts-nocheck", None),
    ("// @ts-nocheck\u{b}", Some(false)),
    ("\u{b}// @ts-nocheck", Some(false)),
    ("//\u{c}@ts-nocheck", None),
    ("// @ts-nocheck\u{c}", Some(false)),
    ("\u{c}// @ts-nocheck", Some(false)),
    ("//\u{a0}@ts-nocheck", None),
    ("// @ts-nocheck\u{a0}", Some(false)),
    ("\u{a0}// @ts-nocheck", Some(false)),
    ("//\u{85}@ts-nocheck", None),
    ("// @ts-nocheck\u{85}", Some(false)),
    ("\u{85}// @ts-nocheck", Some(false)),
    ("// @ts-nocheck\u{2028}", Some(false)),
    ("\u{2028}// @ts-nocheck", Some(false)),
    ("// @ts-nocheck\u{2029}", Some(false)),
    ("\u{2029}// @ts-nocheck", Some(false)),
    ("//\u{feff}@ts-nocheck", None),
    ("// @ts-nocheck\u{feff}", Some(false)),
    ("\u{feff}// @ts-nocheck", Some(false)),
    ("//\u{1680}@ts-nocheck", None),
    ("// @ts-nocheck\u{1680}", Some(false)),
    ("\u{1680}// @ts-nocheck", Some(false)),
    ("//\u{2000}@ts-nocheck", None),
    ("// @ts-nocheck\u{2000}", Some(false)),
    ("\u{2000}// @ts-nocheck", Some(false)),
    ("//\u{2003}@ts-nocheck", None),
    ("// @ts-nocheck\u{2003}", Some(false)),
    ("\u{2003}// @ts-nocheck", Some(false)),
    ("//\u{2009}@ts-nocheck", None),
    ("// @ts-nocheck\u{2009}", Some(false)),
    ("\u{2009}// @ts-nocheck", Some(false)),
    ("//\u{200a}@ts-nocheck", None),
    ("// @ts-nocheck\u{200a}", Some(false)),
    ("\u{200a}// @ts-nocheck", Some(false)),
    ("//\u{200b}@ts-nocheck", None),
    ("// @ts-nocheck\u{200b}", Some(false)),
    ("\u{200b}// @ts-nocheck", Some(false)),
    ("//\u{202f}@ts-nocheck", None),
    ("// @ts-nocheck\u{202f}", Some(false)),
    ("\u{202f}// @ts-nocheck", Some(false)),
    ("//\u{205f}@ts-nocheck", None),
    ("// @ts-nocheck\u{205f}", Some(false)),
    ("\u{205f}// @ts-nocheck", Some(false)),
    ("//\u{3000}@ts-nocheck", None),
    ("// @ts-nocheck\u{3000}", Some(false)),
    ("\u{3000}// @ts-nocheck", Some(false)),
    ("//\u{180e}@ts-nocheck", None),
    ("// @ts-nocheck\u{180e}", Some(false)),
    ("///@ts-nocheck", Some(false)),
    ("// @ts-nocheck/", Some(false)),
    ("/// @ts-nocheck", Some(false)),
    ("//*@ts-nocheck", None),
    ("// @ts-nocheck*", Some(false)),
    ("//:@ts-nocheck", None),
    ("// @ts-nocheck:", Some(false)),
    ("//x@ts-nocheck", None),
    ("// @ts-nocheckx", None),
    ("x// @ts-nocheck", None),
    ("// @ts-nocheck\r", Some(false)),
    ("\r// @ts-nocheck", Some(false)),
    ("//\t \u{a0}@ts-nocheck", None),
    ("// @ts-nocheck\t \u{a0}", Some(false)),
    ("\t \u{a0}// @ts-nocheck", Some(false)),
    ("//@ts-check", Some(true)),
    ("// @ts-check", Some(true)),
    ("// @ts-check ", Some(true)),
    (" // @ts-check", Some(true)),
    ("//  @ts-check", Some(true)),
    ("// @ts-check  ", Some(true)),
    ("  // @ts-check", Some(true)),
    ("//\t@ts-check", Some(true)),
    ("// @ts-check\t", Some(true)),
    ("\t// @ts-check", Some(true)),
    ("//\u{b}@ts-check", None),
    ("// @ts-check\u{b}", Some(true)),
    ("\u{b}// @ts-check", Some(true)),
    ("//\u{c}@ts-check", None),
    ("// @ts-check\u{c}", Some(true)),
    ("\u{c}// @ts-check", Some(true)),
    ("//\u{a0}@ts-check", None),
    ("// @ts-check\u{a0}", Some(true)),
    ("\u{a0}// @ts-check", Some(true)),
    ("//\u{85}@ts-check", None),
    ("// @ts-check\u{85}", Some(true)),
    ("\u{85}// @ts-check", Some(true)),
    ("// @ts-check\u{2028}", Some(true)),
    ("\u{2028}// @ts-check", Some(true)),
    ("// @ts-check\u{2029}", Some(true)),
    ("\u{2029}// @ts-check", Some(true)),
    ("//\u{feff}@ts-check", None),
    ("// @ts-check\u{feff}", Some(true)),
    ("\u{feff}// @ts-check", Some(true)),
    ("//\u{1680}@ts-check", None),
    ("// @ts-check\u{1680}", Some(true)),
    ("\u{1680}// @ts-check", Some(true)),
    ("//\u{2000}@ts-check", None),
    ("// @ts-check\u{2000}", Some(true)),
    ("\u{2000}// @ts-check", Some(true)),
    ("//\u{2003}@ts-check", None),
    ("// @ts-check\u{2003}", Some(true)),
    ("\u{2003}// @ts-check", Some(true)),
    ("//\u{2009}@ts-check", None),
    ("// @ts-check\u{2009}", Some(true)),
    ("\u{2009}// @ts-check", Some(true)),
    ("//\u{200a}@ts-check", None),
    ("// @ts-check\u{200a}", Some(true)),
    ("\u{200a}// @ts-check", Some(true)),
    ("//\u{200b}@ts-check", None),
    ("// @ts-check\u{200b}", Some(true)),
    ("\u{200b}// @ts-check", Some(true)),
    ("//\u{202f}@ts-check", None),
    ("// @ts-check\u{202f}", Some(true)),
    ("\u{202f}// @ts-check", Some(true)),
    ("//\u{205f}@ts-check", None),
    ("// @ts-check\u{205f}", Some(true)),
    ("\u{205f}// @ts-check", Some(true)),
    ("//\u{3000}@ts-check", None),
    ("// @ts-check\u{3000}", Some(true)),
    ("\u{3000}// @ts-check", Some(true)),
    ("//\u{180e}@ts-check", None),
    ("// @ts-check\u{180e}", Some(true)),
    ("///@ts-check", Some(true)),
    ("// @ts-check/", Some(true)),
    ("/// @ts-check", Some(true)),
    ("//*@ts-check", None),
    ("// @ts-check*", Some(true)),
    ("//:@ts-check", None),
    ("// @ts-check:", Some(true)),
    ("//x@ts-check", None),
    ("// @ts-checkx", None),
    ("x// @ts-check", None),
    ("// @ts-check\r", Some(true)),
    ("\r// @ts-check", Some(true)),
    ("//\t \u{a0}@ts-check", None),
    ("// @ts-check\t \u{a0}", Some(true)),
    ("\t \u{a0}// @ts-check", Some(true)),
    ("//@TS-NOCHECK", Some(false)),
    ("// @TS-NOCHECK", Some(false)),
    ("// @TS-NOCHECK ", Some(false)),
    ("//  @TS-NOCHECK", Some(false)),
    ("// @TS-NOCHECK  ", Some(false)),
    ("//\t@TS-NOCHECK", Some(false)),
    ("// @TS-NOCHECK\t", Some(false)),
    ("//\u{b}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{b}", Some(false)),
    ("//\u{c}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{c}", Some(false)),
    ("//\u{a0}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{a0}", Some(false)),
    ("//\u{85}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{85}", Some(false)),
    ("// @TS-NOCHECK\u{2028}", Some(false)),
    ("// @TS-NOCHECK\u{2029}", Some(false)),
    ("//\u{feff}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{feff}", Some(false)),
    ("//\u{1680}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{1680}", Some(false)),
    ("//\u{2000}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{2000}", Some(false)),
    ("//\u{2003}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{2003}", Some(false)),
    ("//\u{2009}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{2009}", Some(false)),
    ("//\u{200a}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{200a}", Some(false)),
    ("//\u{200b}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{200b}", Some(false)),
    ("//\u{202f}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{202f}", Some(false)),
    ("//\u{205f}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{205f}", Some(false)),
    ("//\u{3000}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{3000}", Some(false)),
    ("//\u{180e}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\u{180e}", Some(false)),
    ("///@TS-NOCHECK", Some(false)),
    ("// @TS-NOCHECK/", Some(false)),
    ("//*@TS-NOCHECK", None),
    ("// @TS-NOCHECK*", Some(false)),
    ("//:@TS-NOCHECK", None),
    ("// @TS-NOCHECK:", Some(false)),
    ("//x@TS-NOCHECK", None),
    ("// @TS-NOCHECKx", None),
    ("// @TS-NOCHECK\r", Some(false)),
    ("//\t \u{a0}@TS-NOCHECK", None),
    ("// @TS-NOCHECK\t \u{a0}", Some(false)),
    ("//@Ts-Check", Some(true)),
    ("// @Ts-Check", Some(true)),
    ("// @Ts-Check ", Some(true)),
    ("//  @Ts-Check", Some(true)),
    ("// @Ts-Check  ", Some(true)),
    ("//\t@Ts-Check", Some(true)),
    ("// @Ts-Check\t", Some(true)),
    ("//\u{b}@Ts-Check", None),
    ("// @Ts-Check\u{b}", Some(true)),
    ("//\u{c}@Ts-Check", None),
    ("// @Ts-Check\u{c}", Some(true)),
    ("//\u{a0}@Ts-Check", None),
    ("// @Ts-Check\u{a0}", Some(true)),
    ("//\u{85}@Ts-Check", None),
    ("// @Ts-Check\u{85}", Some(true)),
    ("// @Ts-Check\u{2028}", Some(true)),
    ("// @Ts-Check\u{2029}", Some(true)),
    ("//\u{feff}@Ts-Check", None),
    ("// @Ts-Check\u{feff}", Some(true)),
    ("//\u{1680}@Ts-Check", None),
    ("// @Ts-Check\u{1680}", Some(true)),
    ("//\u{2000}@Ts-Check", None),
    ("// @Ts-Check\u{2000}", Some(true)),
    ("//\u{2003}@Ts-Check", None),
    ("// @Ts-Check\u{2003}", Some(true)),
    ("//\u{2009}@Ts-Check", None),
    ("// @Ts-Check\u{2009}", Some(true)),
    ("//\u{200a}@Ts-Check", None),
    ("// @Ts-Check\u{200a}", Some(true)),
    ("//\u{200b}@Ts-Check", None),
    ("// @Ts-Check\u{200b}", Some(true)),
    ("//\u{202f}@Ts-Check", None),
    ("// @Ts-Check\u{202f}", Some(true)),
    ("//\u{205f}@Ts-Check", None),
    ("// @Ts-Check\u{205f}", Some(true)),
    ("//\u{3000}@Ts-Check", None),
    ("// @Ts-Check\u{3000}", Some(true)),
    ("//\u{180e}@Ts-Check", None),
    ("// @Ts-Check\u{180e}", Some(true)),
    ("///@Ts-Check", Some(true)),
    ("// @Ts-Check/", Some(true)),
    ("//*@Ts-Check", None),
    ("// @Ts-Check*", Some(true)),
    ("//:@Ts-Check", None),
    ("// @Ts-Check:", Some(true)),
    ("//x@Ts-Check", None),
    ("// @Ts-Checkx", None),
    ("// @Ts-Check\r", Some(true)),
    ("//\t \u{a0}@Ts-Check", None),
    ("// @Ts-Check\t \u{a0}", Some(true)),
    ("// @ts-nocheck hello", Some(false)),
    ("/* @ts-nocheck */", None),
    ("\u{feff}//\u{a0}@ts-nocheck", None),
    ("/** @ts-nocheck */", None),
    ("///  \t @ts-nocheck", Some(false)),
    ("////@ts-nocheck", None),
    ("//// @ts-nocheck", None),
    ("//!@ts-nocheck", None),
    ("// @@ts-nocheck", None),
    ("//\u{a0} @ts-nocheck", None),
    ("// \u{a0}@ts-nocheck", None),
    ("// /@ts-nocheck", None),
    ("/// *@ts-nocheck", None),
    ("// hello @ts-nocheck", None),
    ("// @ts-no check", None),
    ("// @ ts-nocheck", None),
    ("// @ts-no-check", None),
    ("#!/usr/bin/env node\n// @ts-nocheck", Some(false)),
    ("#!/usr/bin/env node\n//\u{a0}@ts-nocheck", None),
    ("// @ts-nocheck1", Some(false)),
    ("// @ts-nocheckA", None),
    ("// @ts-nocheck@", Some(false)),
    ("// @ts-nocheck!", Some(false)),
    ("// @ts-nocheck:x", Some(false)),
    ("// @ts-nocheck,", Some(false)),
    ("// @ts-nocheck-", None),
    ("// @ts-nocheck$", Some(false)),
    ("// @ts-nocheck.", Some(false)),
    ("// @ts-nocheck\u{e9}", Some(false)),
    ("// @ts-nocheck\u{3b1}", Some(false)),
    ("// @ts-nocheck\u{a0}x", Some(false)),
    ("// @ts-nocheck(", Some(false)),
    ("// @ts-nocheck_", Some(false)),
    ("// @ts-nocheck x", Some(false)),
    ("// @ts-nocheck\u{200c}", Some(false)),
    ("// @ts-nocheck\n//\u{a0}@ts-check", Some(false)),
    ("// @ts-nocheck\n// @ts-check", Some(true)),
    ("// @ts-check-", None),
    ("//// @ts-check", None),
    ("// @ts-noche\u{212a}ck", None),
    ("// @t\u{17f}-nocheck", None),
    ("// @ts-nocheck0", Some(false)),
    ("// @ts-nocheck9", Some(false)),
    ("// @ts-nocheck`", Some(false)),
    ("// @ts-nocheck{", Some(false)),
    ("// @ts-nocheck\\\\", Some(false)),
    ("// @ts-nocheck^", Some(false)),
    ("// @ts-nocheck\u{1}", Some(false)),
    ("// @ts-nocheck\u{7f}", Some(false)),
    ("// @ts-nocheck\u{1f600}", Some(false)),
    ("// @ts-nocheck=", Some(false)),
    ("// @ts-nocheck#", Some(false)),
    ("// @ts-nocheck[", Some(false)),
    ("// @ts-nocheck<", Some(false)),
    ("// @ts-nocheck\u{0}", Some(false)),
    ("// @ts-nocheck%", Some(false)),
    ("// @ts-nocheck|", Some(false)),
    ("// @ts-nocheck?", Some(false)),
    ("// @ts-nocheck\"", Some(false)),
    ("// @ts-nocheck;", Some(false)),
    ("// @ts-nocheck~", Some(false)),
    ("// @ts-nocheckZ", None),
    ("// @ts-noch\u{130}ck", None),
];

#[test]
fn agrees_with_tsc_7_on_leading_and_trailing_characters() {
    for &(header, expected) in TSC7 {
        for name in ["a.ts", "a.tsx", "a.js"] {
            let source = format!("{header}\nexport const x = 1;\n");
            let allocator = Allocator::default();
            let document = Document::new(&source, name);
            let parsed = solid_syntax::parse(&allocator, &document);
            // U+0085 and U+200B are no ECMAScript white space (oxc #30581, oxc 0.162): a
            // JavaScript file that starts with one is a syntax error, as in Node. TypeScript
            // files still read them as white space, as tsc does.
            if name == "a.js" && header.starts_with(['\u{85}', '\u{200b}']) {
                assert!(parsed.is_err(), "{header:?} is a syntax error as {name}");
                continue;
            }
            let module = parsed.unwrap_or_else(|_| panic!("{header:?} parses as {name}"));
            assert_eq!(ts_check(&module.program), expected, "{header:?} as {name}");
        }
    }
}

/// #170 review: TypeScript 6 (`/^\/\/\/?\s*@([^\s:]+)/`, the name lower-cased) and 7 (ASCII
/// spaces before `@`, a name of ASCII letters and `-`) read some pragmas apart: a file with one
/// is neither checked nor unchecked ([`TypeScope::Unknown`]), whatever the host says. The
/// canonical spellings, which both read alike, decide as before.
#[test]
fn a_pragma_typescript_versions_read_apart_is_unknown() {
    let scope = |header: &str, name: &str| {
        let source = format!("{header}\nexport const x = 1;\n");
        let allocator = Allocator::default();
        let document = Document::new(&source, name);
        let module = solid_syntax::parse(&allocator, &document).unwrap();
        (
            ambiguous(&module.program),
            TypeScope::of(&module.program, TypeScope::Checked),
        )
    };
    for header in [
        // 6 reads a Unicode space after `//`; 7 does not.
        "//\u{a0}@ts-nocheck",
        "//\u{2003}@ts-check",
        // 7 ends the name at a digit or `.`; 6 at a space or `:` only.
        "// @ts-nocheck2",
        "// @ts-nocheck.",
        "// @ts-check0",
        // 6 lower-cases by Unicode rules (the Kelvin sign is `k`); 7 by ASCII.
        "// @ts-nochec\u{212a}",
        // Read by neither, but spelled like one.
        "// @ts-nocheck-reason",
        "// @ts-checked",
        // After a canonical one: still unknown.
        "// @ts-nocheck\n// @ts-nocheck2",
    ] {
        for name in ["a.ts", "a.tsx", "a.js"] {
            assert_eq!(
                scope(header, name),
                (true, TypeScope::Unknown),
                "{header:?} as {name}"
            );
        }
    }
    for (header, ts, js) in [
        ("// @ts-nocheck", TypeScope::Unchecked, TypeScope::Unchecked),
        ("///@ts-check", TypeScope::Checked, TypeScope::Checked),
        (
            "// @TS-NoCheck: legacy",
            TypeScope::Unchecked,
            TypeScope::Unchecked,
        ),
        (
            "//\t@ts-nocheck reason",
            TypeScope::Unchecked,
            TypeScope::Unchecked,
        ),
        ("// a comment", TypeScope::Checked, TypeScope::Checked),
        ("/* @ts-nocheck2 */", TypeScope::Checked, TypeScope::Checked),
    ] {
        assert_eq!(scope(header, "a.ts"), (false, ts), "{header:?}");
        assert_eq!(scope(header, "a.js"), (false, js), "{header:?}");
    }
}

/// #170 round 2 review: only a directive line, matched as a whole comment, is spelled like a
/// pragma. Prose that mentions one (`ts-check` in a sentence, `@ts-nocheck` after other words)
/// never changes the coverage: a canonical pragma before or after it decides, and JavaScript
/// with neither is the host's.
#[test]
fn prose_that_mentions_a_pragma_changes_nothing() {
    let scope = |header: &str, name: &str, programs: TypeScope| {
        let source = format!("{header}\nexport const x = 1;\n");
        let allocator = Allocator::default();
        let document = Document::new(&source, name);
        let module = solid_syntax::parse(&allocator, &document).unwrap();
        (
            ambiguous(&module.program),
            TypeScope::of(&module.program, programs),
        )
    };
    let prose = [
        "// Documentation mentions ts-check here.",
        "// TODO: drop @ts-nocheck once typed",
        "// see ts-nocheck",
        "// eslint-disable-next-line -- @ts-check is in the header",
        "// ts-check",
    ];
    for line in prose {
        for (pragma, expected) in [
            ("// @ts-check", TypeScope::Checked),
            ("// @ts-nocheck", TypeScope::Unchecked),
        ] {
            for header in [format!("{pragma}\n{line}"), format!("{line}\n{pragma}")] {
                for programs in [TypeScope::Checked, TypeScope::Unchecked, TypeScope::Unknown] {
                    assert_eq!(
                        scope(&header, "a.js", programs),
                        (false, expected),
                        "{header:?}"
                    );
                }
            }
        }
        for programs in [TypeScope::Checked, TypeScope::Unchecked, TypeScope::Unknown] {
            assert_eq!(scope(line, "a.js", programs), (false, programs), "{line:?}");
        }
        assert_eq!(
            scope(line, "a.ts", TypeScope::Unknown),
            (false, TypeScope::Checked),
            "{line:?}"
        );
    }
}

/// Whether TypeScript 6.0.3 and 7.0.2 (`tsc -p`, `allowJs` without `checkJs`) check a
/// JavaScript file starting with each header, recorded from their output (#188, research T3:
/// placement, line and block comments, JSDoc, `#!`, BOM, case, spaces). The type layer's text
/// reader (`solid_types`, `Pragma::of`) is held to the same table.
const TSC_6_AND_7: &[(&str, bool, bool)] = &[
    ("// @ts-check\n", true, true),
    ("/* @ts-check */\n", false, false),
    ("/** @ts-check */\n", false, false),
    ("/**\n * @ts-check\n */\n", false, false),
    ("/// @ts-check\n", true, true),
    ("// @TS-CHECK\n", true, true),
    ("// @Ts-Check\n", true, true),
    ("#!/usr/bin/env node\n// @ts-check\n", true, true),
    ("\u{feff}// @ts-check\n", true, true),
    ("\u{feff}#!/usr/bin/env node\n// @ts-check\n", true, true),
    ("/* license */\n// @ts-check\n", true, true),
    ("/** @file x */\n// @ts-check\n", true, true),
    ("\"use client\";\n// @ts-check\n", false, false),
    ("let a = 1;\n// @ts-check\n", false, false),
    ("// @ts-check: on\n", true, true),
    ("// @ts-check because\n", true, true),
    ("// @ts-check2\n", false, true),
    ("//\u{a0}@ts-check\n", true, false),
    ("\u{a0}// @ts-check\n", true, true),
    ("//@ts-check\n", true, true),
    ("//\t@ts-check\n", true, true),
    ("// see @ts-check\n", false, false),
    ("// @ts-check\n// @ts-nocheck\n", false, false),
    ("// @ts-nocheck\n// @ts-check\n", true, true),
    ("// @ts-check\n// see ts-check below\n", true, true),
    ("// @ts-check\r\n", true, true),
    ("// @ts-check*\n", false, true),
    ("//// @ts-check\n", false, false),
    ("\n\n\n// @ts-check\n", true, true),
    ("// @ts-check\u{2028}", true, true),
    ("\u{c}// @ts-check\n", true, true),
    ("\u{b}// @ts-check\n", true, true),
    ("// x\n\u{feff}// @ts-check\n", true, true),
    ("// @ts-check\u{2003}more\n", true, true),
    ("// @ts-chec\u{212a}\n", true, false),
];

/// The coverage fact against [`TSC_6_AND_7`], for a JavaScript file no checking program holds:
/// checked (or unknown) where both versions check it, never checked where neither does,
/// unknown where they disagree.
#[test]
fn coverage_from_the_file_agrees_with_tsc_6_and_7() {
    for &(header, six, seven) in TSC_6_AND_7 {
        let source = format!("{header}/** @type {{number}} */\nexport const y = \"s\";\n");
        let allocator = Allocator::default();
        let document = Document::new(&source, "a.js");
        // A file the parser refuses (a `#!` after a BOM) runs no rule.
        let Ok(module) = solid_syntax::parse(&allocator, &document) else {
            continue;
        };
        let scope = TypeScope::of(&module.program, TypeScope::Unchecked);
        match (six, seven) {
            (true, true) => assert_ne!(scope, TypeScope::Unchecked, "{header:?}"),
            (false, false) => assert_ne!(scope, TypeScope::Checked, "{header:?}"),
            _ => assert_eq!(scope, TypeScope::Unknown, "{header:?}"),
        }
    }
}
