//! Known starts of strings (`solid_semantic::values::Values::prefix`): templates, `+`, `const`
//! reads, the order of questions, and cost on long chains.

use oxc_allocator::Allocator;
use oxc_ast::ast::{BindingPattern, VariableDeclarator};
use oxc_ast_visit::{Visit, walk};
use solid_kernel::Document;
use solid_semantic::values::Values;
use solid_semantic::{Imports, build_scoping};

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

/// The known start of each `const` named `q…`'s initializer, in source order. With `values_first`,
/// every initializer is asked through [`Values::of`] first (the order of questions must not
/// change an answer).
fn starts(source: &str, values_first: bool) -> Vec<(String, Option<String>)> {
    let source = format!("{source}\nexport {{}};");
    let allocator = Allocator::default();
    let document = Document::new(&source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let values = Values::find(&module.program, &scoping, &imports, None, false);
    struct Ask<'v> {
        values: &'v Values,
        scoping: &'v solid_semantic::Scoping,
        values_first: bool,
        found: Vec<(String, Option<String>)>,
    }
    impl<'a> Visit<'a> for Ask<'_> {
        fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
            if let BindingPattern::BindingIdentifier(id) = &declarator.id
                && id.name.starts_with('q')
                && let Some(init) = &declarator.init
            {
                if self.values_first {
                    self.values.of(self.scoping, init);
                }
                let start = self.values.prefix(self.scoping, init);
                self.found
                    .push((id.name.to_string(), start.map(|start| start.to_string())));
                // Not into the initializer: the cost inputs are deep chains.
                return;
            }
            walk::walk_variable_declarator(self, declarator);
        }
    }
    let mut ask = Ask {
        values: &values,
        scoping: &scoping,
        values_first,
        found: Vec::new(),
    };
    ask.visit_program(&module.program);
    ask.found
}

fn check(source: &str, expected: &[(&str, Option<&str>)]) {
    for values_first in [false, true] {
        let found = starts(source, values_first);
        let expected: Vec<(String, Option<String>)> = expected
            .iter()
            .map(|(name, start)| (name.to_string(), start.map(str::to_owned)))
            .collect();
        assert_eq!(found, expected, "values first: {values_first}\n{source}");
    }
}

#[test]
fn templates_and_concatenation() {
    check(
        r#"
        declare const code: string;
        declare const n: number;
        const qa = `javascript:${code}`;
        const qb = "javascript:" + code;
        const qc = "java" + ("script:" + code);
        const qd = `${"java"}${"script"}:${code}x`;
        const qe = `a${1}b${code}c`;
        const qf = 1 + ("x" + code);
        const qg = code + "javascript:";
        const qh = n + 1;
        const qi = `${code}`;
        const qj = "java" + "script:";
        const qk = ("javascript:" + code) + code;
        const ql = `${`javascript:${code}`}more`;
        const qm = code ? "javascript:a" : "javascript:b";
        const qn = (code ? "javascript:a" : "javascript:b") + code;
        const qo = (code ? "javascript:a" : 1) + code;
        "#,
        &[
            ("qa", Some("javascript:")),
            ("qb", Some("javascript:")),
            ("qc", Some("javascript:")),
            ("qd", Some("javascript:")),
            ("qe", Some("a1b")),
            ("qf", Some("1x")),
            ("qg", None),
            ("qh", None),
            ("qi", Some("")),
            ("qj", Some("javascript:")),
            ("qk", Some("javascript:")),
            ("ql", Some("javascript:")),
            ("qm", Some("javascript:")),
            ("qn", Some("javascript:")),
            ("qo", None),
        ],
    );
}

#[test]
fn const_reads() {
    check(
        r#"
        declare const code: string;
        const scheme = `javascript:${code}`;
        const qa = scheme;
        const qb = scheme + "!";
        const qc = `${scheme}`;
        const later = () => qd;
        const qd = late;
        const late = `javascript:${code}`;
        let mutable = "javascript:";
        const qe = mutable + code;
        "#,
        &[
            ("qa", Some("javascript:")),
            ("qb", Some("javascript:")),
            ("qc", Some("javascript:")),
            // A read of a `const` declared later (in walk order) has no start.
            ("qd", None),
            ("qe", None),
        ],
    );
}

/// A choice of strings where one starts with another: their common start is the shorter one.
#[test]
fn one_of_strings_where_one_starts_with_another() {
    check(
        r#"
        declare const u: () => boolean;
        declare const code: string;
        const scheme = u() ? "javascript:" : "javascript:void";
        const qa = scheme;
        const qb = `${scheme}${code}`;
        const qc = u() ? "data:" : "da";
        "#,
        &[
            ("qa", Some("javascript:")),
            ("qb", Some("javascript:")),
            ("qc", Some("da")),
        ],
    );
}

#[test]
fn opaque_modules_have_none() {
    let found = starts(
        "declare const code: string; const qa = `javascript:${code}`; eval('');",
        false,
    );
    assert_eq!(found, vec![("qa".to_owned(), None)]);
}

/// A chain of `n` dynamic operands after a known scheme, a template of `n` substitutions, and `n`
/// `const`s each reading the one before: linear work in `n` (the scaling kit's counter). The
/// parse of a long chain needs a large stack.
#[test]
fn long_chains_are_linear() {
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(|| {
            scaling::assert_linear(
                "Values::prefix, long + chain and template",
                512,
                |n| {
                    let mut source =
                        String::from("declare const c: string;\nconst qa = \"javascript:\"");
                    for _ in 0..n {
                        source.push_str(" + c");
                    }
                    source.push_str(";\nconst qb = `javascript:");
                    for _ in 0..n {
                        source.push_str("${c}x");
                    }
                    source.push_str("`;\n");
                    source
                },
                |source| {
                    let found = starts(source, false);
                    assert_eq!(found[0].1.as_deref(), Some("javascript:"));
                    assert_eq!(found[1].1.as_deref(), Some("javascript:"));
                },
            );
            scaling::assert_linear(
                "Values::prefix, const chain",
                256,
                |n| {
                    let mut source =
                        String::from("declare const c: string;\nconst s0 = `javascript:${c}`;\n");
                    for index in 1..n {
                        source.push_str(&format!("const s{index} = s{} + c;\n", index - 1));
                    }
                    source.push_str(&format!("const qa = s{};\n", n - 1));
                    source
                },
                |source| {
                    let found = starts(source, false);
                    assert_eq!(found[0].1.as_deref(), Some("javascript:"));
                },
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
