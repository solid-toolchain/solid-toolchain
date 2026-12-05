//! `load` per language, the lazy token table, the origin table, and the two tool-side filters.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use oxc_allocator::Allocator;
use oxc_span::Span;
use solid_frontend::{Language, LoadOptions, load};
use solid_kernel::Diagnostic;

#[test]
fn a_script_is_parsed_and_authored_throughout() {
    let allocator = Allocator::default();
    let source = "export const A = (props) => <div class={props.c}>{props.x}</div>;";
    let front = load(&allocator, "a.tsx", source, &LoadOptions::default()).unwrap();
    assert!(matches!(front.language, Language::Script(st) if st.is_typescript() && st.is_jsx()));
    assert!(!front.module.is_tsrx());
    assert!(front.origin.is_authored());
    assert_eq!(front.source(), source);
    let tokens = front.tokens().expect("a table");
    tokens.check_lossless(source).unwrap();
    // Nothing is filtered on a script, even a span-less warning.
    let warning = Diagnostic::warning("solid/x", Span::default(), "w");
    assert!(front.admits(&warning));
    assert_eq!(front.admit(vec![warning.clone()]), vec![warning]);
}

#[test]
fn a_script_reports_the_compiles_errors() {
    let allocator = Allocator::default();
    let error = load(&allocator, "a.vue", "x", &LoadOptions::default())
        .err()
        .unwrap();
    assert_eq!(error.code, "solid/configuration");
    let error = load(&allocator, "a.tsx", "const = ;", &LoadOptions::default())
        .err()
        .unwrap();
    assert_eq!(error.code, "solid/parse");
    assert!(matches!(Language::of(""), Ok(Language::Script(_))));
    assert_eq!(Language::of("v.tsrx"), Ok(Language::Tsrx));
}

#[cfg(feature = "tsrx")]
mod tsrx {
    use oxc_ast::AstKind;
    use oxc_ast_visit::Visit;
    use oxc_span::GetSpan;
    use solid_frontend::{on_entry_boundaries, suggestion_loads, suggestions_load};
    use solid_kernel::{Edit, Suggestion};

    use super::*;

    fn span_of(source: &str, text: &str) -> Span {
        let start = source.find(text).expect("text in source") as u32;
        Span::new(start, start + text.len() as u32)
    }

    const SOURCE: &str = "import { a } from \"./a\";\n\nexport function View(props) @{\n  const label = a(props.x);\n  @switch (props.kind) {\n    @case 1: {\n      <b title={label}>one</b>\n    }\n    @default: {\n      <i>{label}</i>\n    }\n  }\n}\n";

    #[test]
    fn a_tsrx_file_is_lowered_with_its_tokens_and_origin() {
        let allocator = Allocator::default();
        let front = load(&allocator, "v.tsrx", SOURCE, &LoadOptions::default()).unwrap();
        assert_eq!(front.language, Language::Tsrx);
        assert!(front.module.is_tsrx());
        assert_eq!(front.source(), SOURCE);
        front
            .tokens()
            .expect("the TSRX table")
            .check_lossless(SOURCE)
            .unwrap();
        assert!(
            !front.origin.is_authored(),
            "the @case blocks borrow their spans"
        );

        // The `<Match>` built for `@case 1` spans the case's block and is generated; the
        // authored `<b>` inside it is not.
        struct Find<'o>(&'o solid_syntax::origin::Origin, Vec<(String, Span, bool)>);
        impl<'a> Visit<'a> for Find<'_> {
            fn enter_node(&mut self, kind: AstKind<'a>) {
                if let AstKind::JSXElement(element) = kind {
                    let name = element.opening_element.name.to_string();
                    self.1.push((name, kind.span(), self.0.is_generated(kind)));
                }
            }
        }
        let mut find = Find(&front.origin, Vec::new());
        find.visit_program(&front.module.program);
        let element = |name: &str| find.1.iter().find(|(n, ..)| n == name).cloned().unwrap();
        let (_, matched, generated) = element("Match");
        assert!(generated && !matched.is_empty());
        assert!(front.origin.is_generated_span(matched));
        let (_, bold, generated) = element("b");
        assert_eq!(
            (bold, generated),
            (span_of(SOURCE, "<b title={label}>one</b>"), false)
        );
        assert!(element("Switch").2);
    }

    #[test]
    fn a_tsrx_file_reports_the_frontends_errors() {
        let allocator = Allocator::default();
        let error = load(
            &allocator,
            "v.tsrx",
            "export function V() @{ <p>",
            &LoadOptions::default(),
        )
        .err()
        .unwrap();
        assert_eq!(error.code, "solid/parse");
        // `tsrx` reads any path as TSRX.
        let front = load(
            &allocator,
            "v.tsx",
            "export function V() @{ <p /> }",
            &LoadOptions::default().tsrx(true),
        )
        .unwrap();
        assert!(front.module.is_tsrx());
    }

    #[test]
    fn diagnostics_on_generated_code_are_not_admitted() {
        let allocator = Allocator::default();
        let front = load(&allocator, "v.tsrx", SOURCE, &LoadOptions::default()).unwrap();
        let generated = front
            .origin
            .generated()
            .iter()
            .map(|(span, _)| *span)
            .find(|span| front.origin.is_generated_span(*span))
            .unwrap();
        let authored = span_of(SOURCE, "props.kind");
        let on = |span| Diagnostic::warning("solid/x", span, "w");
        assert!(front.admits(&on(authored)));
        assert!(!front.admits(&on(generated)));
        assert!(!front.admits(&on(Span::default())));
        // A compile error is reported wherever it points.
        assert!(front.admits(&Diagnostic::error("solid/x", Span::default(), "e")));
        let kept = front.admit(vec![on(generated), on(authored), on(Span::default())]);
        assert_eq!(kept, vec![on(authored)]);
    }

    #[test]
    fn fixes_must_edit_authored_tokens_and_reload_as_tsrx() {
        let allocator = Allocator::default();
        let front = load(&allocator, "v.tsrx", SOURCE, &LoadOptions::default()).unwrap();
        let tokens = front.tokens().unwrap();
        let fix = |edits: Vec<Edit>| Suggestion::new("fix", edits);

        // Renaming an authored binding everywhere: whole tokens, and the file still lowers.
        let renamed = fix(SOURCE
            .match_indices("label")
            .map(|(at, _)| Edit::new(Span::new(at as u32, at as u32 + 5), "text"))
            .collect());
        assert!(
            renamed
                .edits
                .iter()
                .all(|edit| on_entry_boundaries(tokens, edit.span))
        );
        assert!(front.admits_suggestion(&renamed));

        // Cutting a token in half.
        let at = span_of(SOURCE, "label").start;
        assert!(!front.admits_suggestion(&fix(vec![Edit::new(Span::new(at, at + 2), "")])));
        // Deleting the `@` of `@switch`: whole tokens, but the result is not TSRX any more.
        let at = span_of(SOURCE, "@switch").start;
        assert!(!front.admits_suggestion(&fix(vec![Edit::new(Span::new(at, at + 1), "")])));
        // Replacing what only generated nodes span.
        let generated = front
            .origin
            .generated()
            .iter()
            .map(|(span, _)| *span)
            .find(|span| front.origin.is_generated_span(*span))
            .unwrap();
        assert!(!front.admits_suggestion(&fix(vec![Edit::new(generated, "<p />")])));
        // An insertion between tokens.
        let at = span_of(SOURCE, "const label").start;
        assert!(front.admits_suggestion(&fix(vec![Edit::new(Span::new(at, at), "// note\n  ")])));

        let mut diagnostic = Diagnostic::warning("solid/x", span_of(SOURCE, "label"), "w");
        diagnostic.suggestions = vec![
            renamed.clone(),
            fix(vec![Edit::new(Span::new(at, at + 2), "")]),
        ];
        let kept = front.admit(vec![diagnostic]);
        assert_eq!(kept[0].suggestions, vec![renamed.clone()]);

        // The load deferred (a host that checks fixes when it shows them): `admit_unverified`
        // keeps a fix only the load refuses, and `suggestion_loads`, from the text alone,
        // refuses it; `admit` is the two together.
        let at = span_of(SOURCE, "@switch").start;
        let not_tsrx = fix(vec![Edit::new(Span::new(at, at + 1), "")]);
        assert!(front.admits_suggestion_edits(&not_tsrx));
        assert!(!suggestion_loads(front.language, SOURCE, &not_tsrx));
        assert!(suggestion_loads(front.language, SOURCE, &renamed));
        let mut diagnostic = Diagnostic::warning("solid/x", span_of(SOURCE, "label"), "w");
        diagnostic.suggestions = vec![not_tsrx.clone(), renamed.clone()];
        let kept = front.admit_unverified(vec![diagnostic.clone()]);
        assert_eq!(kept[0].suggestions, vec![not_tsrx.clone(), renamed.clone()]);
        assert_eq!(front.admit(vec![diagnostic])[0].suggestions, vec![renamed]);
        // Overlapping edits, or edits past the text, are never applied.
        let overlapping = Suggestion {
            message: "fix".to_owned(),
            edits: vec![
                Edit::new(Span::new(at, at + 3), ""),
                Edit::new(Span::new(at + 1, at + 2), ""),
            ],
            verify: false,
        };
        assert!(!suggestion_loads(front.language, SOURCE, &overlapping));
        let past = fix(vec![Edit::new(Span::new(0, SOURCE.len() as u32 + 1), "")]);
        assert!(!suggestion_loads(front.language, SOURCE, &past));
        // A script's fixes are the rules' own (tested by applying and compiling them).
        let script = Language::of("v.tsx").unwrap();
        assert!(suggestion_loads(script, "x", &not_tsrx));
    }

    /// `n` empty elements in a TSRX fragment, each with a `className` a fix renames.
    fn many_elements(n: usize) -> String {
        let mut source = String::from("export function View() @{\n<>\n");
        for _ in 0..n {
            source.push_str("<div className=\"a\"></div>\n");
        }
        source.push_str("</>\n}\n");
        source
    }

    /// The fixes of a file are checked together (a load per group of fixes that keep clear of
    /// one another), with the verdicts a load per fix gives: fixes that load, fixes that break
    /// the file wherever they sit among the others, overlapping, adjacent, repeated and
    /// out-of-range ones, and an insertion where another fix's edit ends.
    #[test]
    fn fixes_checked_together_get_the_verdicts_of_a_load_each() {
        let source = many_elements(40);
        let fix = |edits: Vec<Edit>| Suggestion {
            message: "fix".to_owned(),
            edits,
            verify: false,
        };
        let starts: Vec<u32> = source
            .match_indices("className")
            .map(|(at, _)| at as u32)
            .collect();
        let mut fixes = Vec::new();
        for (i, &at) in starts.iter().enumerate() {
            let rename = fix(vec![Edit::new(Span::new(at, at + 9), "class")]);
            match i % 7 {
                // Breaks the file: the element's `<` deleted.
                1 => fixes.push(fix(vec![Edit::new(Span::new(at - 5, at - 4), "")])),
                // Two edits, one of them breaking the file (an unclosed string).
                2 => fixes.push(fix(vec![
                    Edit::new(Span::new(at, at + 9), "class"),
                    Edit::new(Span::new(at + 11, at + 12), ""),
                ])),
                // An insertion where the rename ends, beside the rename.
                3 => {
                    fixes.push(rename);
                    fixes.push(fix(vec![Edit::new(Span::new(at + 9, at + 9), "x")]));
                }
                // Overlapping edits, then edits past the text.
                4 => fixes.push(fix(vec![
                    Edit::new(Span::new(at, at + 5), ""),
                    Edit::new(Span::new(at + 2, at + 3), ""),
                ])),
                5 => fixes.push(fix(vec![Edit::new(
                    Span::new(at, source.len() as u32 + 1),
                    "",
                )])),
                // The same fix twice.
                6 => {
                    fixes.push(rename.clone());
                    fixes.push(rename);
                }
                _ => fixes.push(rename),
            }
        }
        // A fix with no edits, and one that breaks the file at its very start.
        fixes.push(fix(Vec::new()));
        fixes.push(fix(vec![Edit::new(Span::new(0, 6), "")]));
        let refs: Vec<&Suggestion> = fixes.iter().collect();
        let each: Vec<bool> = refs
            .iter()
            .map(|suggestion| suggestion_loads(Language::Tsrx, &source, suggestion))
            .collect();
        assert!(each.iter().any(|loads| *loads) && each.iter().any(|loads| !*loads));
        assert_eq!(suggestions_load(Language::Tsrx, &source, &refs), each);
        assert!(suggestions_load(Language::Tsrx, &source, &[]).is_empty());
        // A script's fixes are the rules' own.
        let script = Language::of("v.tsx").unwrap();
        assert_eq!(suggestions_load(script, "x", &refs[..2]), vec![true, true]);
    }

    /// n fixes of one file cost a load or so, not n (a load per fix took seconds): the work
    /// (`solid_kernel::work`, counted, never timed) is linear in the fixes and the file.
    #[test]
    fn a_thousand_fixes_of_one_file_are_checked_in_a_few_loads() {
        /// The file loaded once (its allocator and source leaked), and its fixes.
        struct Loaded {
            front: solid_frontend::FrontEnd<'static>,
            diagnostics: Vec<Diagnostic>,
        }
        crate::scaling::assert_linear(
            "FrontEnd::admit, one fix per element",
            256,
            |n| {
                let source: &'static str = Box::leak(many_elements(n).into_boxed_str());
                let allocator: &'static Allocator = Box::leak(Box::default());
                let front = load(allocator, "v.tsrx", source, &LoadOptions::default()).unwrap();
                let diagnostics: Vec<Diagnostic> = source
                    .match_indices("className")
                    .map(|(at, _)| {
                        let span = Span::new(at as u32, at as u32 + 9);
                        let mut diagnostic = Diagnostic::warning("solid/x", span, "w");
                        diagnostic.suggestions = vec![Suggestion {
                            message: "fix".to_owned(),
                            edits: vec![Edit::new(span, "class")],
                            verify: false,
                        }];
                        diagnostic
                    })
                    .collect();
                (Loaded { front, diagnostics }, n)
            },
            |(loaded, n)| {
                let kept = loaded.front.admit(loaded.diagnostics.clone());
                assert_eq!(kept.len(), *n);
                assert!(kept.iter().all(|d| d.suggestions.len() == 1));
            },
        );
    }

    /// The edits a rule writes as TSX for a shorthand attribute and a dynamic tag are respelled
    /// as TSRX by `admit` (`solid_tsrx::spelling`), then checked like any fix.
    #[test]
    fn fixes_are_respelled_in_tsrx_where_the_mapping_is_exact() {
        const SOURCE: &str = concat!(
            "export function V(p) @{\n",
            "  const as = p.as;\n",
            "  const value = p.value;\n",
            "  const s = \"</{as}>\";\n",
            "  <{as} id={value}>\n",
            "    <{ as } id={value} />\n",
            "    <{as}>{s}</{as}>\n",
            "    <input {value} title={value} />\n",
            "  </{ as }>\n",
            "}\n",
        );
        let allocator = Allocator::default();
        let front = load(&allocator, "v.tsrx", SOURCE, &LoadOptions::default()).unwrap();
        // What a rule writes: every use of the two locals read from `p`.
        let uses = |name: &str| -> Vec<Span> {
            let mut found = Vec::new();
            let mut from = SOURCE.find("const s").unwrap();
            while let Some(at) = SOURCE[from..].find(name) {
                let start = from + at;
                from = start + name.len();
                let before = SOURCE.as_bytes()[start - 1];
                let after = SOURCE.as_bytes()[from];
                // Whole identifiers in code: not the string, not `title=`.
                if !before.is_ascii_alphanumeric()
                    && !after.is_ascii_alphanumeric()
                    && before != b'/'
                    && !(before == b'{' && SOURCE.as_bytes()[start - 2] == b'/')
                    && after != b'='
                {
                    found.push(Span::new(start as u32, from as u32));
                }
            }
            found
        };
        let mut edits: Vec<Edit> = uses("as")
            .into_iter()
            .map(|span| Edit::new(span, "p.as"))
            .chain(
                uses("value")
                    .into_iter()
                    .map(|span| Edit::new(span, "p.value")),
            )
            .collect();
        edits.sort_by_key(|edit| edit.span.start);
        let mut diagnostic = Diagnostic::warning("solid/x", span_of(SOURCE, "p.as"), "w");
        diagnostic.suggestions = vec![Suggestion::new("fix", edits)];
        // As the rule wrote it, the fix is not TSRX.
        assert!(!front.admits_suggestion(&diagnostic.suggestions[0]));
        let kept = front.admit(vec![diagnostic]);
        let fixed = kept[0].suggestions[0].apply(SOURCE);
        assert_eq!(
            fixed,
            concat!(
                "export function V(p) @{\n",
                "  const as = p.as;\n",
                "  const value = p.value;\n",
                "  const s = \"</{as}>\";\n",
                "  <{p.as} id={p.value}>\n",
                "    <{ p.as } id={p.value} />\n",
                "    <{p.as}>{s}</{p.as}>\n",
                "    <input value={p.value} title={p.value} />\n",
                "  </{ p.as }>\n",
                "}\n",
            )
        );
        assert!(
            load(
                &Allocator::default(),
                "v.tsrx",
                &fixed,
                &LoadOptions::default()
            )
            .is_ok()
        );

        // An edit with no TSRX spelling stays dropped: a shorthand's value removed would be
        // `value={}`, which does not reload.
        const OTHER: &str = "export function V(value) @{\n  <input {value} />\n}\n";
        let front = load(&allocator, "v.tsrx", OTHER, &LoadOptions::default()).unwrap();
        let at = OTHER.find("{value}").unwrap() as u32 + 1;
        let mut diagnostic = Diagnostic::warning("solid/x", Span::new(at, at + 5), "w");
        diagnostic.suggestions = vec![Suggestion::new(
            "fix",
            vec![Edit::new(Span::new(at, at + 5), "")],
        )];
        assert!(front.admit(vec![diagnostic])[0].suggestions.is_empty());
    }

    /// Every `.tsrx` input of the repository that the compile lowers loads, with a lossless
    /// table.
    #[test]
    fn every_repository_tsrx_input_loads() {
        let repo =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/solid_diff/probes");
        let mut loaded = 0;
        for entry in std::fs::read_dir(repo).unwrap().filter_map(Result::ok) {
            let path = entry.path();
            if path.extension().is_none_or(|extension| extension != "tsrx") {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let name = path.to_string_lossy().into_owned();
            let allocator = Allocator::default();
            let compiled = solid_tsrx::lower_module(
                &allocator,
                &source,
                Some(&name),
                solid_tsrx::DEFAULT_MODULE_NAME,
            )
            .is_ok();
            let front = load(&allocator, &name, &source, &LoadOptions::default());
            assert_eq!(front.is_ok(), compiled, "{name}");
            if let Ok(front) = front {
                front
                    .tokens()
                    .expect("a table")
                    .check_lossless(&source)
                    .unwrap();
                loaded += 1;
            }
        }
        assert!(loaded >= 25, "{loaded}");
    }
}

#[cfg(not(feature = "tsrx"))]
#[test]
fn without_the_feature_tsrx_is_a_configuration_error() {
    let allocator = Allocator::default();
    let error = load(
        &allocator,
        "v.tsrx",
        "export function V() @{ <p /> }",
        &LoadOptions::default(),
    )
    .err()
    .unwrap();
    assert_eq!(error.code, "solid/configuration");
}
