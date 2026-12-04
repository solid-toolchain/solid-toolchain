//! `solid_check::fix`: the shared removal edits, on the layouts the reviews found breaking a
//! rule's own edit (rev-facts-pr28 B1/B3, sol-facts-pr28 #3, sol-pr13). Every edited source here
//! is parsed again; the compile-level property (each removal compiles like the source written
//! without the node) is `solid_compile/tests/removal.rs`.

#[path = "support/scaling.rs"]
mod scaling;

use oxc_allocator::Allocator;
use oxc_ast::ast::{Argument, JSXOpeningElement, Statement};
use oxc_ast_visit::{Visit, walk};
use solid_check::fix::{self, PlainComments, Refusal, Removal};
use solid_kernel::{Edit, SourceType};
use solid_syntax::comments::Kinds;

fn apply(source: &str, edits: &[Edit]) -> String {
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    for edit in edits {
        out.push_str(&source[at..edit.span.start as usize]);
        out.push_str(&edit.replacement);
        at = edit.span.end as usize;
    }
    out.push_str(&source[at..]);
    out
}

fn parses(source: &str) -> bool {
    let allocator = Allocator::default();
    solid_syntax::parse_source(&allocator, source, SourceType::tsx()).is_ok()
}

/// Removes attribute `index` of the first element whose opening tag holds `name`.
fn attribute(source: &str, index: usize, plain: PlainComments) -> Result<String, Refusal> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).expect("parses");
    struct First<'m, 'a> {
        module: &'m solid_syntax::Module<'a>,
        index: usize,
        plain: PlainComments,
        removal: Option<Removal>,
    }
    impl<'a> Visit<'a> for First<'_, 'a> {
        fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
            if self.removal.is_none() {
                self.removal = Some(fix::remove_attribute(
                    self.module,
                    &element.attributes,
                    self.index,
                    self.plain,
                ));
            }
            walk::walk_jsx_opening_element(self, element);
        }
    }
    let mut first = First {
        module: &module,
        index,
        plain,
        removal: None,
    };
    first.visit_program(&module.program);
    match first.removal.expect("an element") {
        Removal::Edits(edits) => {
            let out = apply(source, &edits);
            assert!(parses(&out), "{out:?} does not parse (from {source:?})");
            Ok(out)
        }
        Removal::Refused(refusal) => Err(refusal),
    }
}

fn argument(source: &str, index: usize) -> Result<String, Refusal> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).expect("parses");
    let Statement::ExpressionStatement(statement) = &module.program.body[0] else {
        panic!("a call statement")
    };
    let arguments: &[Argument<'_>] = match &statement.expression {
        oxc_ast::ast::Expression::CallExpression(call) => &call.arguments,
        oxc_ast::ast::Expression::ChainExpression(chain) => match &chain.expression {
            oxc_ast::ast::ChainElement::CallExpression(call) => &call.arguments,
            _ => panic!("a call"),
        },
        _ => panic!("a call"),
    };
    match fix::remove_argument(&module, arguments, index, PlainComments::Drop) {
        Removal::Edits(edits) => {
            let out = apply(source, &edits);
            assert!(parses(&out), "{out:?} does not parse (from {source:?})");
            Ok(out)
        }
        Removal::Refused(refusal) => Err(refusal),
    }
}

/// Removes statement `index` of the program (`top`) or of the body of the first function
/// declaration.
fn statement(source: &str, index: usize, top: bool) -> Result<String, Refusal> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).expect("parses");
    let removal = if top {
        fix::remove_statement(
            &module,
            Some(&module.program.directives),
            &module.program.body,
            index,
            PlainComments::Drop,
        )
    } else {
        let function = module
            .program
            .body
            .iter()
            .find_map(|statement| match statement {
                Statement::FunctionDeclaration(function) => Some(function),
                Statement::ExportDeclaration(export) => match &export.declaration {
                    oxc_ast::ast::Declaration::FunctionDeclaration(function) => Some(function),
                    _ => None,
                },
                _ => None,
            })
            .expect("a function");
        let body = function.body.as_ref().expect("a body");
        fix::remove_statement(
            &module,
            Some(&body.directives),
            &body.statements,
            index,
            PlainComments::Drop,
        )
    };
    match removal {
        Removal::Edits(edits) => {
            let out = apply(source, &edits);
            assert!(parses(&out), "{out:?} does not parse (from {source:?})");
            Ok(out)
        }
        Removal::Refused(refusal) => Err(refusal),
    }
}

#[test]
fn a_line_comment_before_the_attribute_keeps_its_line_break() {
    // rev-facts-pr28 B1: the old edit wrote `// keep identity>`.
    let source = "const A = () => (\n  <For\n    each={xs}\n    // keep identity\n    keyed>\n    {(i) => <b>{i}</b>}\n  </For>\n);\n";
    assert_eq!(
        attribute(source, 1, PlainComments::Drop).unwrap(),
        "const A = () => (\n  <For\n    each={xs}\n    // keep identity\n    >\n    {(i) => <b>{i}</b>}\n  </For>\n);\n"
    );
    // On the same line as the comment's element, CRLF, self-closing.
    for (source, expected) in [
        (
            "<For each={p.x} // c\n keyed>{x}</For>;",
            "<For each={p.x} // c\n >{x}</For>;",
        ),
        (
            "<For each={p.x} // c\r\n keyed>{x}</For>;",
            "<For each={p.x} // c\r\n >{x}</For>;",
        ),
        (
            "<For each={p.x} // c\n keyed/>;",
            "<For each={p.x} // c\n />;",
        ),
        (
            "<For each={p.x} // c\u{2028} keyed/>;",
            "<For each={p.x} // c\u{2028} />;",
        ),
        (
            "<For each={p.x} // c\r keyed/>;",
            "<For each={p.x} // c\r />;",
        ),
    ] {
        assert_eq!(attribute(source, 1, PlainComments::Drop).unwrap(), expected);
    }
}

#[test]
fn an_attribute_on_its_own_line_goes_with_its_line() {
    for nl in ["\n", "\r\n", "\u{2028}", "\u{2029}", "\r"] {
        let source = format!("<div{nl}  a=\"1\"{nl}  b={{2}}{nl}  c{nl}/>;");
        let expected = format!("<div{nl}  a=\"1\"{nl}  c{nl}/>;");
        assert_eq!(
            attribute(&source, 1, PlainComments::Drop).unwrap(),
            expected,
            "{nl:?}"
        );
    }
}

#[test]
fn attributes_on_one_line_keep_one_separator() {
    let cases = [
        ("<a b c/>;", 1, "<a b/>;"),
        ("<a b c/>;", 0, "<a c/>;"),
        ("<a b c d/>;", 1, "<a b d/>;"),
        // No space between the attributes: a space stays where the names would meet.
        ("<a b={1}c={2}/>;", 0, "<a c={2}/>;"),
        ("<a b={1}c={2}/>;", 1, "<a b={1}/>;"),
        ("<a b=\"x\"c d/>;", 1, "<a b=\"x\"d/>;"),
        // A comment on either side stays.
        ("<a /* x */ b /* y */ c/>;", 1, "<a /* x */ b /* y */ />;"),
        ("<a b /* y */ c/>;", 0, "<a /* y */ c/>;"),
        ("<a {...p} b {...q}/>;", 1, "<a {...p} {...q}/>;"),
    ];
    for (source, index, expected) in cases {
        assert_eq!(
            attribute(source, index, PlainComments::Drop).unwrap(),
            expected,
            "{source}"
        );
    }
}

#[test]
fn a_meaningful_comment_inside_the_attribute_refuses_the_edit() {
    // rev2-facts-pr28 B3 and sol-facts-pr28 #3: the pragma was deleted with the attribute.
    let cases = [
        (
            "/* @jsxImportSource @solidjs/web */",
            Kinds::JSX_IMPORT_SOURCE,
        ),
        ("/* @refresh skip */", Kinds::REFRESH),
        ("/* @refresh reload */", Kinds::REFRESH),
        ("/*@once*/", Kinds::STATIC_MARKER),
        ("/* @ts-ignore */", Kinds::TS_DIRECTIVE),
        ("/* #__PURE__ */", Kinds::PURE),
        ("/* webpackChunkName: \"x\" */", Kinds::BUNDLER_MAGIC),
        ("/** @type {boolean} */", Kinds::JSDOC),
        ("/* istanbul ignore next */", Kinds::COVERAGE),
        ("/*! keep */", Kinds::LEGAL),
        ("/* eslint-disable-line */", Kinds::LINT_DIRECTIVE),
        ("/* @custom-tool */", Kinds::ANNOTATION),
    ];
    for (comment, kind) in cases {
        let source =
            format!("<For each={{[1]}} keyed={{{comment} true}}>{{x => <b>{{x}}</b>}}</For>;");
        match attribute(&source, 1, PlainComments::Drop) {
            Err(Refusal::Meaningful(kinds)) => {
                assert!(kinds.contains(kind), "{comment}: {kinds:?}")
            }
            other => panic!("{comment}: {other:?}"),
        }
    }
    // A line comment inside the value.
    let source = "<For each={[1]} keyed={// @refresh skip\n true}>{x}</For>;";
    assert!(matches!(
        attribute(source, 1, PlainComments::Drop),
        Err(Refusal::Meaningful(_))
    ));
}

#[test]
fn a_plain_comment_inside_goes_with_the_attribute_unless_the_caller_keeps_them() {
    let source = "<For each={[1]} keyed={/* c */ true}>{x}</For>;";
    assert_eq!(
        attribute(source, 1, PlainComments::Drop).unwrap(),
        "<For each={[1]}>{x}</For>;"
    );
    assert_eq!(
        attribute(source, 1, PlainComments::Refuse),
        Err(Refusal::Comment)
    );
    // A comment outside the attribute that means something for the file, not for the next
    // node, never refuses it (one that does: `a_next_node_directive_before_the_node_refuses`).
    let source =
        "/* @jsxImportSource @solidjs/web */\n<For each={[1]} /*! legal */ keyed>{x}</For>;";
    assert_eq!(
        attribute(source, 1, PlainComments::Refuse).unwrap(),
        "/* @jsxImportSource @solidjs/web */\n<For each={[1]} /*! legal */ >{x}</For>;"
    );
}

#[test]
fn a_statement_keeps_the_boundary_asi_gave_the_one_before() {
    // sol-pr13: deleting `"use server";` made `seed()(() => {})`.
    let source = "export async function calc() {\n  const n = seed()\n  \"use server\";\n  (() => {})\n  return typeof n;\n}\n";
    assert_eq!(
        statement(source, 1, false).unwrap(),
        "export async function calc() {\n  const n = seed();\n  (() => {})\n  return typeof n;\n}\n"
    );
    for next in [
        "[1].map(f)",
        "`x`",
        "+1",
        "-1",
        "/re/.test(s)",
        "<T,>(x: T) => x",
        ".5",
    ] {
        let source = format!("let a = b\nfoo();\n{next}\n");
        let out = statement(&source, 1, true).unwrap();
        assert_eq!(out, format!("let a = b;\n{next}\n"), "{next}");
    }
    // Nothing to insert: the statement before ends with `;` or a block, or the next one cannot
    // continue it.
    for (source, expected) in [
        ("let a = b;\nfoo();\n(x)\n", "let a = b;\n(x)\n"),
        ("function f() {}\nfoo();\n(x)\n", "function f() {}\n(x)\n"),
        ("let a = b\nfoo()\nbar()\n", "let a = b\nbar()\n"),
        ("if (a) {}\nfoo();\n(x)\n", "if (a) {}\n(x)\n"),
        ("class A {}\nfoo();\n[x]\n", "class A {}\n[x]\n"),
    ] {
        assert_eq!(statement(source, 1, true).unwrap(), expected, "{source}");
    }
    // A body ending in an expression statement needs one: `if (a) b` then `(x)`.
    assert_eq!(
        statement("if (a) b\nfoo();\n(x)\n", 1, true).unwrap(),
        "if (a) b;\n(x)\n"
    );
    // After a directive.
    assert_eq!(
        statement("\"use strict\"\nfoo();\n(x)\n", 0, true).unwrap(),
        "\"use strict\";\n(x)\n"
    );
}

#[test]
fn a_statement_whose_removal_makes_a_directive_is_refused() {
    assert_eq!(
        statement("foo();\n\"use strict\";\nwith (a) {}\n", 0, true),
        Err(Refusal::Directive)
    );
    assert_eq!(
        statement("function f() {\n  foo();\n  'use server';\n}\n", 0, false),
        Err(Refusal::Directive)
    );
    // Not the first statement, or not a string: fine.
    assert!(statement("a();\nfoo();\n\"x\";\n", 1, true).is_ok());
    assert!(statement("foo();\n(\"x\");\n", 0, true).is_ok());
}

#[test]
fn statements_keep_comments_and_line_breaks() {
    for (source, index, expected) in [
        ("a();\nfoo();\nb();\n", 1, "a();\nb();\n"),
        ("a(); // why\nfoo();\nb();\n", 1, "a(); // why\nb();\n"),
        ("a();\nfoo(); // why\nb();\n", 1, "a();\n// why\nb();\n"),
        ("a(); foo(); b();\n", 1, "a(); b();\n"),
        ("a();foo();b();\n", 1, "a();b();\n"),
        ("/* c */ foo();\n", 0, "/* c */\n"),
        ("a();\r\nfoo();\r\nb();\r\n", 1, "a();\r\nb();\r\n"),
        ("a();\u{2028}foo();\u{2028}b();", 1, "a();\u{2028}b();"),
        ("foo();", 0, ""),
        ("a();\nfoo();", 1, "a();\n"),
    ] {
        assert_eq!(
            statement(source, index, true).unwrap(),
            expected,
            "{source:?}"
        );
    }
    assert_eq!(
        statement("a();\nfoo(/* @__PURE__ */ x());\n", 1, true),
        Err(Refusal::Meaningful(Kinds::PURE))
    );
}

#[test]
fn arguments_take_their_comma() {
    for (source, index, expected) in [
        ("f(a, b, c);", 0, "f(b, c);"),
        ("f(a, b, c);", 1, "f(a, c);"),
        ("f(a, b, c);", 2, "f(a, b);"),
        ("f(a, b,);", 1, "f(a,);"),
        ("f(a);", 0, "f();"),
        ("f(a,);", 0, "f();"),
        ("f(a /* x */, b);", 1, "f(a /* x */);"),
        ("f(a, /* x */ b);", 0, "f(/* x */ b);"),
        ("f(a, // x\n  b);", 0, "f(// x\n  b);"),
        ("f(a // x\n, b);", 1, "f(a // x\n);"),
        ("f(\n  a,\n  b,\n);", 0, "f(\n  b,\n);"),
        ("f(\n  a,\n  b\n);", 1, "f(\n  a\n);"),
        ("f(...a, b);", 0, "f(b);"),
    ] {
        assert_eq!(argument(source, index).unwrap(), expected, "{source}");
    }
    assert!(matches!(
        argument("f(a, /* webpackChunkName: \"x\" */ b);", 1),
        Err(Refusal::Meaningful(_))
    ));
    assert!(matches!(argument("f(a);", 3), Err(Refusal::Layout)));
}

/// fable2-pr50 K2b: a next-node directive with plain comments between it and the node still
/// applies to the node after the removed one (`tsc` skips `//` lines after a directive, a
/// minifier reads `@__PURE__` through any comment).
#[test]
fn a_next_node_directive_through_plain_comments_refuses() {
    for (source, index, kind) in [
        (
            "// @ts-ignore\n// note\nfoo(1);\nbar(2);\n",
            0,
            Kinds::TS_DIRECTIVE,
        ),
        (
            "/* @__PURE__ */ /* note */ foo();\nbar();\n",
            0,
            Kinds::PURE,
        ),
        ("/* @__PURE__ */\n// note\nfoo();\nbar();\n", 0, Kinds::PURE),
        (
            "a();\n/** @type {number} */\n// note\nfoo();\nbar();\n",
            1,
            Kinds::JSDOC,
        ),
        (
            "a();\n/* istanbul ignore next */\n// note\nfoo();\nbar();\n",
            1,
            Kinds::COVERAGE,
        ),
    ] {
        assert_eq!(
            statement(source, index, true),
            Err(Refusal::Meaningful(kind)),
            "{source:?}"
        );
    }
    assert_eq!(
        argument("f(/* @__PURE__ */ /* n */ g(), h());", 0),
        Err(Refusal::Meaningful(Kinds::PURE))
    );
    let source = "<div\n  // @ts-expect-error\n  // note\n  bad={1}\n  other={2}\n/>;";
    assert_eq!(
        attribute(source, 0, PlainComments::Drop),
        Err(Refusal::Meaningful(Kinds::TS_DIRECTIVE))
    );
    // The run ends at a token: a directive before an earlier statement stays its own.
    assert!(statement("// @ts-ignore\na();\n// note\nfoo();\nbar();\n", 1, true).is_ok());
}

/// fable2-pr50: removing the file's first statement makes the comments after it the file's
/// leading ones, so a misplaced `// @ts-nocheck` would become the file's pragma.
#[test]
fn a_removal_never_makes_a_ts_pragma() {
    for source in [
        "foo(1);\n// @ts-nocheck\nbar(2);\n",
        "foo(1); // @ts-nocheck\nbar(2);\n",
        "// why\nfoo(1);\n// @ts-check\nbar(2);\n",
        "#!/usr/bin/env node\nfoo(1);\n// @ts-nocheck\nbar(2);\n",
    ] {
        assert_eq!(
            statement(source, 0, true),
            Err(Refusal::Meaningful(Kinds::TS_DIRECTIVE)),
            "{source:?}"
        );
    }
    // Not the first statement, or no pragma after it: fine.
    assert!(statement("a();\nfoo(1);\n// @ts-nocheck\nbar(2);\n", 1, true).is_ok());
    assert!(statement("foo(1);\n// note\nbar(2);\n", 0, true).is_ok());
}

/// Issue #57: TypeScript reads a `///` directive and the `@jsx` pragmas only before the first
/// token too (recorded from `tsc` 7.0 for `@jsxImportSource`): no removal brings one there.
#[test]
fn a_removal_never_makes_a_positional_pragma() {
    for source in [
        "foo(1);\n/** @jsxImportSource preact */\nbar(2);\n",
        "foo(1);\n/* @jsx h */\nbar(2);\n",
        "foo(1);\n/// <reference types=\"vite/client\" />\nbar(2);\n",
    ] {
        assert!(
            matches!(statement(source, 0, true), Err(Refusal::Meaningful(_))),
            "{source:?}"
        );
    }
    // `@ts-ignore` applies to the next line wherever it is.
    assert!(statement("foo(1);\n// note\nbar(2);\n", 0, true).is_ok());
}

/// The fixes of one pass, each a removal of `indices` (statements of the program), the ones
/// `solid_syntax::head::keep_head` keeps applied together: the text after the pass, and how
/// many were applied.
fn pass(source: &str, indices: &[usize]) -> (String, usize) {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).expect("parses");
    let suggestions: Vec<solid_kernel::Suggestion> = indices
        .iter()
        .filter_map(|&index| {
            fix::remove_statement(
                &module,
                Some(&module.program.directives),
                &module.program.body,
                index,
                PlainComments::Drop,
            )
            .edits()
        })
        .map(|edits| solid_kernel::Suggestion::new("Remove it", edits))
        .collect();
    let all: Vec<&solid_kernel::Suggestion> = suggestions.iter().collect();
    let keep = solid_syntax::head::keep_head(source, SourceType::tsx(), &all);
    let kept: Vec<&solid_kernel::Suggestion> = all
        .iter()
        .zip(&keep)
        .filter(|(_, keep)| **keep)
        .map(|(suggestion, _)| *suggestion)
        .collect();
    let out = solid_syntax::head::apply(source, kept.iter().copied());
    assert!(parses(&out), "{out:?} does not parse (from {source:?})");
    (out, kept.len())
}

/// Issue #57: two removals applied in one pass (a host's "fix all") bring a comment after both
/// to the top although neither does alone; the combined result is checked, and the second waits
/// for the next pass, where its own check refuses it.
#[test]
fn removals_applied_together_never_make_a_positional_pragma() {
    for pragma in [
        "// @ts-nocheck",
        "// @ts-check",
        "/** @jsxImportSource preact */",
        "/// <reference types=\"vite/client\" />",
        // #60: Deno, dprint and Biome read their whole-file directives only at the top.
        "// deno-fmt-ignore-file",
        "// deno-lint-ignore-file",
        "// dprint-ignore-file",
        "// biome-ignore-all lint: generated",
    ] {
        let source = format!("foo(1);\nfoo(2);\n{pragma}\nbar(3);\n");
        // Each alone is safe: the first leaves `foo(2)` before the pragma, the second is not
        // the first statement.
        assert!(statement(&source, 0, true).is_ok(), "{source:?}");
        assert!(statement(&source, 1, true).is_ok(), "{source:?}");
        let (once, applied) = pass(&source, &[0, 1]);
        assert_eq!(applied, 1, "{source:?}");
        assert_eq!(once, format!("foo(2);\n{pragma}\nbar(3);\n"));
        // The next pass offers the other again: refused, the pragma stays where it was read.
        assert!(statement(&once, 0, true).is_err(), "{once:?}");
        let allocator = Allocator::default();
        let module =
            solid_syntax::parse_source(&allocator, &once, SourceType::tsx()).expect("parses");
        assert_eq!(solid_semantic::pragmas::ts_check(&module.program), None);
    }
    // A pragma after a third statement stays after it: both are applied in one pass.
    let (once, applied) = pass(
        "foo(1);\nfoo(2);\nfoo(3);\n// @ts-nocheck\nbar();\n",
        &[0, 1],
    );
    assert_eq!(applied, 2);
    assert_eq!(once, "foo(3);\n// @ts-nocheck\nbar();\n");
}

/// Issue #57: removals of the statements before a string make it a directive (`"use client"`
/// would turn the file into a client module), together too.
#[test]
fn removals_applied_together_never_make_a_directive() {
    let source = "foo(1);\nfoo(2);\n\"use client\";\nbar();\n";
    let (once, applied) = pass(source, &[0, 1]);
    assert_eq!(applied, 1);
    assert_eq!(once, "foo(2);\n\"use client\";\nbar();\n");
    assert_eq!(statement(&once, 0, true), Err(Refusal::Directive));
}

/// fable-pr50 K1: the parse keeps no parentheses, so a parenthesized argument's span is inside
/// them; cutting it left `f(())` or `f(a))`. Refused, wherever it stands.
#[test]
fn a_parenthesized_argument_is_refused() {
    for (source, index) in [
        ("f((a));", 0),
        ("f(a, (b));", 1),
        ("f(a, ((b)) /* c */);", 1),
        ("f((a), b);", 0),
        ("f((a, c), b);", 0),
        ("f(a, (b), c);", 1),
        ("f( /* c */ (a) );", 0),
        ("f?.((a));", 0),
        ("f<T>((a));", 0),
        ("g()((a));", 0),
    ] {
        assert_eq!(argument(source, index), Err(Refusal::Layout), "{source}");
    }
    // The call's own parentheses, whatever its callee ends with.
    for (source, index, expected) in [
        ("f?.(a);", 0, "f?.();"),
        ("f<T>(a);", 0, "f<T>();"),
        ("g()(a);", 0, "g()();"),
        ("(f)(a, b);", 1, "(f)(a);"),
        ("f(/* c */ a);", 0, "f(/* c */ );"),
        ("new F(a, b);", 0, "new F(b);"),
    ] {
        let out = if source.starts_with("new") {
            new_argument(source, index)
        } else {
            argument(source, index)
        };
        assert_eq!(out.unwrap(), expected, "{source}");
    }
}

fn new_argument(source: &str, index: usize) -> Result<String, Refusal> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).expect("parses");
    let Statement::ExpressionStatement(statement) = &module.program.body[0] else {
        panic!("a statement")
    };
    let oxc_ast::ast::Expression::NewExpression(call) = &statement.expression else {
        panic!("a new")
    };
    match fix::remove_argument(&module, &call.arguments, index, PlainComments::Drop) {
        Removal::Edits(edits) => {
            let out = apply(source, &edits);
            assert!(parses(&out), "{out:?} does not parse (from {source:?})");
            Ok(out)
        }
        Removal::Refused(refusal) => Err(refusal),
    }
}

/// fable-pr50 K2: a comment right before the node that applies to the next node would apply to
/// the one after the removed node (esbuild then drops `bar()`; `tsc` hides `bar(2)`'s error).
#[test]
fn a_next_node_directive_before_the_node_refuses() {
    for (source, index, kind) in [
        ("/* @__PURE__ */ foo();\nbar();\n", 0, Kinds::PURE),
        ("// @ts-ignore\nfoo(1);\nbar(2);\n", 0, Kinds::TS_DIRECTIVE),
        (
            "a();\n// @ts-expect-error\nfoo(1);\nbar(2);\n",
            1,
            Kinds::TS_DIRECTIVE,
        ),
        (
            "/* istanbul ignore next */\nfoo();\nbar();\n",
            0,
            Kinds::COVERAGE,
        ),
        (
            "// eslint-disable-next-line\nfoo();\nbar();\n",
            0,
            Kinds::LINT_DIRECTIVE,
        ),
        // #60: the formatters' and the other tools' next-node directives.
        (
            "// deno-fmt-ignore\nfoo();\nbar();\n",
            0,
            Kinds::LINT_DIRECTIVE,
        ),
        (
            "// dprint-ignore\nfoo();\nbar();\n",
            0,
            Kinds::LINT_DIRECTIVE,
        ),
        (
            "// prettier-ignore\nfoo();\nbar();\n",
            0,
            Kinds::LINT_DIRECTIVE,
        ),
        (
            "// biome-ignore lint: x\nfoo();\nbar();\n",
            0,
            Kinds::LINT_DIRECTIVE,
        ),
        (
            "// rome-ignore lint: x\nfoo();\nbar();\n",
            0,
            Kinds::LINT_DIRECTIVE,
        ),
        (
            "// oxlint-disable-next-line\nfoo();\nbar();\n",
            0,
            Kinds::LINT_DIRECTIVE,
        ),
        (
            "// stylelint-disable-next-line\nfoo();\nbar();\n",
            0,
            Kinds::LINT_DIRECTIVE,
        ),
        (
            "// noinspection X\nfoo();\nbar();\n",
            0,
            Kinds::LINT_DIRECTIVE,
        ),
        ("// $FlowFixMe\nfoo();\nbar();\n", 0, Kinds::LINT_DIRECTIVE),
        (
            "// deno-coverage-ignore\nfoo();\nbar();\n",
            0,
            Kinds::COVERAGE,
        ),
        ("/* c8 ignore next */\nfoo();\nbar();\n", 0, Kinds::COVERAGE),
        ("// v8 ignore next\nfoo();\nbar();\n", 0, Kinds::COVERAGE),
        ("/** @type {number} */\nfoo();\nbar();\n", 0, Kinds::JSDOC),
        ("/* @refresh skip */\nfoo();\nbar();\n", 0, Kinds::REFRESH),
        ("/* @custom */ foo();\nbar();\n", 0, Kinds::ANNOTATION),
    ] {
        match statement(source, index, true) {
            Err(Refusal::Meaningful(kinds)) => assert!(kinds.contains(kind), "{source:?}"),
            other => panic!("{source:?}: {other:?}"),
        }
    }
    // An attribute and an argument.
    let source = "<div\n  // @ts-expect-error\n  bad={1}\n  other={2}\n/>;";
    assert!(matches!(
        attribute(source, 0, PlainComments::Drop),
        Err(Refusal::Meaningful(_))
    ));
    assert!(matches!(
        argument("f(\n  // @ts-expect-error\n  a,\n  b);", 0),
        Err(Refusal::Meaningful(_))
    ));
    assert_eq!(
        argument("f(/* @__PURE__ */ g(), h());", 0),
        Err(Refusal::Meaningful(Kinds::PURE))
    );
    // A last argument's comment goes with it (inside the deleted text): refused as before.
    assert_eq!(
        argument("f(a, /* @__PURE__ */ g());", 1),
        Err(Refusal::Meaningful(Kinds::PURE))
    );
    // The node after a directive is not the removed one: fine.
    assert_eq!(
        statement("// @ts-ignore\nfoo(1);\nbar(2);\n", 1, true).unwrap(),
        "// @ts-ignore\nfoo(1);\n"
    );
    assert_eq!(
        argument("f(a, /* @__PURE__ */ g());", 0).unwrap(),
        "f(/* @__PURE__ */ g());"
    );
    // File-level comments: a `@ts-nocheck` pragma, a legal comment, a plain one.
    for source in [
        "// @ts-nocheck\nfoo();\nbar();\n",
        "//! legal\nfoo();\nbar();\n",
        "// why\nfoo();\nbar();\n",
    ] {
        assert!(statement(source, 0, true).is_ok(), "{source:?}");
    }
}

/// One removal per attribute of an element with n, 2n and 4n attributes (each after a comment),
/// and one per statement of a body with n, 2n and 4n statements: each answer is local (the
/// whitespace around the node and O(log n) lookups), so asking for all of them is linear.
/// Counted work (`solid_kernel::work`: the whitespace and the comments each removal looks at),
/// never timed.
#[test]
fn removals_are_linear() {
    /// `source` parsed once, for the life of the test (its allocator leaked).
    fn parsed(source: String) -> solid_syntax::Module<'static> {
        let allocator: &'static Allocator = Box::leak(Box::default());
        let source: &'static str = Box::leak(source.into_boxed_str());
        solid_syntax::parse_source(allocator, source, SourceType::tsx()).unwrap()
    }
    let attributes = |n: usize| {
        let mut source = String::from("<div\n");
        for i in 0..n {
            source.push_str(&format!("  // c{i}\n  a{i}={{/* v */ {i}}}\n"));
        }
        source.push_str("/>;\n");
        parsed(source)
    };
    let statements = |n: usize| {
        let mut source = String::from("function f() {\n");
        for i in 0..n {
            source.push_str(&format!("  let a{i} = g() // c\n  /* @__PURE__ */ h();\n"));
        }
        source.push_str("}\n");
        parsed(source)
    };
    let remove_attributes = |module: &solid_syntax::Module<'_>| {
        let Statement::ExpressionStatement(statement) = &module.program.body[0] else {
            unreachable!()
        };
        let oxc_ast::ast::Expression::JSXElement(element) = &statement.expression else {
            unreachable!()
        };
        let attributes = &element.opening_element.attributes;
        let removed = (0..attributes.len())
            .filter(|&i| {
                fix::remove_attribute(module, attributes, i, PlainComments::Drop)
                    .edits()
                    .is_some()
            })
            .count();
        assert!(removed > 0);
    };
    let remove_statements = |module: &solid_syntax::Module<'_>| {
        let Statement::FunctionDeclaration(function) = &module.program.body[0] else {
            unreachable!()
        };
        let body = function.body.as_ref().unwrap();
        let removed = (0..body.statements.len())
            .filter(|&i| {
                fix::remove_statement(
                    module,
                    Some(&body.directives),
                    &body.statements,
                    i,
                    PlainComments::Drop,
                )
                .edits()
                .is_some()
            })
            .count();
        assert!(removed > 0);
    };
    scaling::assert_linear("removals, attributes", 1_000, attributes, remove_attributes);
    scaling::assert_linear("removals, statements", 1_000, statements, remove_statements);
}

// imports:begin
/// Removes specifier `index` of the first import declaration.
fn specifier(source: &str, index: usize) -> Result<String, Refusal> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).expect("parses");
    let Some(Statement::ImportDeclaration(declaration)) = module.program.body.first() else {
        panic!("an import first: {source}");
    };
    let specifiers = declaration.specifiers.as_deref().expect("specifiers");
    match fix::remove_specifier(&module, specifiers, index, PlainComments::Drop) {
        Removal::Edits(edits) => {
            let out = apply(source, &edits);
            assert!(parses(&out), "{out}");
            Ok(out)
        }
        Removal::Refused(refusal) => Err(refusal),
    }
}

/// A named import goes with its own comma; a comment between it and the comma before keeps
/// that comma and its line break (gate-pr34 C: `render, // c⏎ For` lost the comment's line
/// break and swallowed the `}`).
#[test]
fn named_imports_take_their_comma() {
    for (source, index, expected) in [
        (
            "import { a, b, c } from \"m\";",
            0,
            "import { b, c } from \"m\";",
        ),
        (
            "import { a, b, c } from \"m\";",
            1,
            "import { a, c } from \"m\";",
        ),
        (
            "import { a, b, c } from \"m\";",
            2,
            "import { a, b } from \"m\";",
        ),
        (
            "import { a, b, } from \"m\";",
            1,
            "import { a, } from \"m\";",
        ),
        (
            "import { a as x, \"b\" as y } from \"m\";",
            1,
            "import { a as x } from \"m\";",
        ),
        ("import { a } from \"m\";", 0, "import { } from \"m\";"),
        (
            "import D, { a } from \"m\";",
            1,
            "import D, { } from \"m\";",
        ),
        (
            "import D, { a, b } from \"m\";",
            1,
            "import D, { b } from \"m\";",
        ),
        (
            "import D, { a, b } from \"m\";",
            2,
            "import D, { a } from \"m\";",
        ),
        (
            "import { a, // keep\n b } from \"m\";",
            1,
            "import { a, // keep\n } from \"m\";",
        ),
        (
            "import { a, /* keep */ b } from \"m\";",
            1,
            "import { a, /* keep */ } from \"m\";",
        ),
        (
            "import { a, /* keep */ b } from \"m\";",
            0,
            "import { /* keep */ b } from \"m\";",
        ),
        (
            "import {\n  a, // the a\n  b,\n} from \"m\";",
            0,
            "import {\n  // the a\n  b,\n} from \"m\";",
        ),
        (
            "import {\n  a,\n  b,\n} from \"m\";",
            1,
            "import {\n  a,\n} from \"m\";",
        ),
    ] {
        assert_eq!(
            specifier(source, index).as_deref(),
            Ok(expected),
            "{source} [{index}]"
        );
    }
    // A default or namespace import is no named one; a meaningful comment inside refuses.
    assert_eq!(
        specifier("import D, { a } from \"m\";", 0),
        Err(Refusal::Layout)
    );
    assert!(matches!(
        specifier("import { a, /* @__PURE__ */ b } from \"m\";", 1),
        Err(Refusal::Meaningful(_))
    ));
}
// imports:end
