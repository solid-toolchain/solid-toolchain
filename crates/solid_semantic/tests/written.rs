//! Text the program writes (`solid_semantic::written`): every result leaf known to the
//! constants, the result only as no string, or a read of closed data no code writes; else the
//! first dynamic leaf with its source; `Unknown` for what the constants do not answer.

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Host};
use solid_semantic::values::Source;
use solid_semantic::written::{Unwritten, Written, written};
use solid_semantic::{Imports, Values, build_scoping};

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

const PRELUDE: &str = r#"import { imported } from "./elsewhere";
const H = "<b>x</b>";
const ICONS = { home: "<svg/>", away: "<i/>" };
const DEEP = { nested: { away: "<i/>" } };
const NESTED = { home: "<svg/>", inner: { on: true }, f() {} };
export const SHARED = { home: "<svg/>", away: "<i/>" };
const KEPT = { home: "<svg/>" };
keep(KEPT);
const WRITTEN = { home: "<svg/>" };
export const write = (html) => { WRITTEN.home = "" + html; };
let mutable = "<b>m</b>";
export const set = (html) => { mutable = html; };
"#;

/// What `expression` writes, in a module with the prelude (`props` and `c` parameters).
fn of(expression: &str) -> Written {
    let source = format!(
        "{PRELUDE}export const f = (props, c) => {{ return 0; }};\nexport const out = (props, c) => __mark({expression});\n"
    );
    of_source(&source)
}

fn of_source(source: &str) -> Written {
    use oxc_ast_visit::Visit;
    /// What the argument of `__mark(...)` writes.
    struct Marked<'f> {
        values: &'f Values,
        calls: &'f Calls,
        scoping: &'f solid_semantic::Scoping,
        found: Option<Written>,
    }
    impl<'a> Visit<'a> for Marked<'_> {
        fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
            if call.callee.is_specific_id("__mark") {
                let argument = call.arguments[0].to_expression();
                self.found = Some(written(self.values, self.calls, self.scoping, argument));
            }
            oxc_ast_visit::walk::walk_call_expression(self, call);
        }
    }
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let values = Values::find(&module.program, &scoping, &imports, None, false);
    let mut marked = Marked {
        values: &values,
        calls: &calls,
        scoping: &scoping,
        found: None,
    };
    marked.visit_program(&module.program);
    marked.found.expect("a mark")
}

fn source_of(written: Written) -> Option<Source> {
    match written {
        Written::Dynamic { source, .. } => Some(source),
        _ => None,
    }
}

#[test]
fn constants_and_closed_data_are_written_text() {
    for expression in [
        "\"<b>a</b>\"",
        "H",
        "`<b>${H}</b>`",
        "c ? \"<b>a</b>\" : \"<i>b</i>\"",
        "c && H",
        "props.show && H",
        "props.n > 1 && H",
        "!props.x",
        "ICONS.home",
        "ICONS[props.key]",
        "DEEP.nested.away",
        // Per key (#65 item 1): a primitive beside a nested object or a function.
        "NESTED.home",
        "NESTED[\"home\"]",
        // A `+` or a template is made of what its operands write.
        "ICONS.home + H",
        "`<p>${ICONS.home}</p>`",
        "(ICONS).home",
        "ICONS.home as string",
        "null",
        // One read of an array of literals written in place (sol-pr20's tuple).
        "([\"<b>x</b>\", \"<i>x</i>\"] as const)[0]",
        "[\"<b>x</b>\", `<i>x</i>`, 1, null, true][props.i]",
        "10n",
    ] {
        assert_eq!(of(expression), Written::Constant, "{expression}");
    }
}

#[test]
fn other_sources_are_dynamic() {
    for (expression, source) in [
        ("props.html", Source::Member),
        ("f(props)", Source::Call),
        ("imported", Source::Import),
        ("mutable", Source::Binding),
        ("WRITTEN.home", Source::Member),
        ("c ? H : props.html", Source::Member),
        ("props.html || H", Source::Member),
        ("props.html ?? H", Source::Member),
        ("H + props.html", Source::Member),
        ("`<p>${props.html}</p>`", Source::Member),
        ("c", Source::Parameter),
        // A dynamic leaf beside the module's own data not proven closed.
        ("c ? DEEP.nested : props.html", Source::Member),
        // The module's own data passed on (an alias, a call, a read handing out one of its
        // objects): code of the module may write through what it is given.
        ("DEEP.nested", Source::Member),
        ("NESTED.inner", Source::Member),
        ("NESTED.f", Source::Member),
        ("KEPT.home", Source::Member),
        ("c ? H : KEPT.home", Source::Member),
        ("KEPT.home + H", Source::Member),
        // An array literal holding anything else, or read deeper than once.
        ("[\"<b>x</b>\", props.html][0]", Source::Member),
        ("[\"<b>x</b>\", ...props.list][0]", Source::Member),
        ("[[\"<b>x</b>\"]][0][0]", Source::Member),
        ("[`<b>${props.html}</b>`][0]", Source::Member),
        // A type says nothing of where a value comes from (sol-pr20-r2 1).
        ("props.html as \"<i>trusted</i>\"", Source::Member),
        ("(props.html as any) as \"<i>trusted</i>\"", Source::Member),
        ("props.html satisfies string", Source::Member),
        ("props.html!", Source::Member),
        ("imported as \"<i>trusted</i>\"", Source::Import),
    ] {
        let found = of(expression);
        assert_eq!(source_of(found), Some(source), "{expression}: {found:?}");
    }
    // The first dynamic leaf, in source order.
    let Written::Dynamic { span, .. } = of("c ? props.a : props.b") else {
        panic!("dynamic");
    };
    assert_eq!(span.end - span.start, "props.a".len() as u32);
}

#[test]
fn what_the_constants_do_not_answer_is_unknown_with_its_reason() {
    // A classic script maybe: opaque constants.
    assert_eq!(
        of_source("const H = \"<b/>\";\n__mark(H);\n"),
        Written::Unknown(Unwritten::Opaque)
    );
    let eval = format!("{PRELUDE}eval(\"\");\nexport const out = (props, c) => __mark(H);\n");
    assert_eq!(of_source(&eval), Written::Unknown(Unwritten::Opaque));
    // A literal is text the module writes even there, and so is what only literals make.
    for expression in [
        "\"<b/>\"",
        "`<b/>`",
        "c ? \"<b>a</b>\" : \"<i>b</i>\"",
        "c && \"<b/>\"",
        "\"<b>\" + 1 + `</b>`",
        "`<b>${\"x\"}</b>`",
        "(\"<b/>\" as string)",
        "null",
    ] {
        let opaque =
            format!("eval(\"\");\nexport const out = (props, c) => __mark({expression});\n");
        assert_eq!(of_source(&opaque), Written::Constant, "{expression}");
    }
    for expression in [
        "props.html",
        "c ? \"<b/>\" : props.html",
        "\"<b>\" + f()",
        "`${c}`",
    ] {
        let opaque =
            format!("eval(\"\");\nexport const out = (props, c) => __mark({expression});\n");
        assert_eq!(
            of_source(&opaque),
            Written::Unknown(Unwritten::Opaque),
            "{expression}"
        );
    }
    // A read that can only throw: not folded, and no text written in place.
    let early = format!(
        "{PRELUDE}export const out = () => {{ const v = __mark(LATE); const LATE = \"<b/>\"; return v; }};\n"
    );
    assert!(
        matches!(
            of_source(&early),
            Written::Unknown(Unwritten::Unfolded { .. })
        ),
        "{:?}",
        of_source(&early)
    );
}

/// The module's own data literal, exported, that the module neither passes on nor writes:
/// another module may write it, so it is a member read from elsewhere, as on main.
#[test]
fn the_modules_own_exported_data_is_dynamic() {
    for expression in ["SHARED.home", "c ? H : SHARED.home", "SHARED.home + H"] {
        assert_eq!(
            source_of(of(expression)),
            Some(Source::Member),
            "{expression}: {:?}",
            of(expression)
        );
    }
}

/// Review of #73/#65, blocker 3: closure and write evidence are answered independently, so an
/// export or an escape seen first never masks a write of the module from a prop. Each was
/// `Unknown(Unclosed)` on 7b34d563.
#[test]
fn an_export_or_an_escape_never_masks_a_write() {
    for source in [
        "export const data = { body: \"x\" };\nexport const out = (props) => { data.body = props.body; return __mark(data.body); };\n",
        "const data = { body: \"x\" };\nexport { data };\nexport const out = (props) => { data.body = props.body; return __mark(data.body); };\n",
        "export const data = { body: \"x\" };\nexport const out = (props) => { Object.assign(data, { body: props.body }); return __mark(data.body); };\n",
        "export const data = { inner: { html: \"x\" } };\nconst member = data.inner;\nexport const out = (props) => { member.html = props.html; return __mark(data.inner.html); };\n",
        "const data = { inner: { html: \"x\" } };\nconst member = data.inner;\nexport const out = (props) => { member.html = props.html; return __mark(data.inner.html); };\n",
        // Round 2: a write whose value is always a primitive.
        "export const data = { body: \"x\" };\nexport const out = (props) => { data.body = `${props.body}`; return __mark(data.body); };\n",
        "export const data = { body: \"\" };\nexport const out = (props) => { data.body += props.body; return __mark(data.body); };\n",
    ] {
        let found = of_source(source);
        assert_eq!(
            source_of(found),
            Some(Source::Member),
            "{source}: {found:?}"
        );
    }
}

/// A string literal one byte past what the constants hold.
fn long() -> String {
    format!("\"{}\"", "a".repeat(solid_semantic::values::MAX_TEXT + 1))
}

#[test]
fn a_text_too_long_to_hold_is_written_and_hides_nothing() {
    let long = long();
    // The literal, a template, a `const` bound to one, and texts made of them.
    for expression in [
        long.clone(),
        format!("({long} as string)"),
        format!("`{}`", "a".repeat(solid_semantic::values::MAX_TEXT + 1)),
        format!("{long} + H"),
        format!("H + {long} + \"<i/>\""),
        format!("`<p>${{{long}}}</p>`"),
        format!("c ? {long} : H"),
        format!("{long} + ICONS.home"),
    ] {
        assert_eq!(of(&expression), Written::Constant, "{:.60}", expression);
    }
    let bound =
        format!("{PRELUDE}const LONG = {long};\nexport const out = (props, c) => __mark(LONG);\n");
    assert_eq!(of_source(&bound), Written::Constant);
    let joined = format!(
        "{PRELUDE}const LONG = {long};\nexport const out = (props, c) => __mark(LONG + H);\n"
    );
    assert_eq!(of_source(&joined), Written::Constant);
    // sol-pr20-r2's follow-up: the dynamic operand beside it is still found.
    for (expression, source) in [
        (format!("{long} + f(props)"), Source::Call),
        (format!("f(props) + {long}"), Source::Call),
        (format!("{long} + props.html + H"), Source::Member),
        (format!("`${{{long}}}${{props.html}}`"), Source::Member),
        (format!("({long} + (H + (mutable + H)))"), Source::Binding),
        (format!("{long} + (c ? H : imported)"), Source::Import),
    ] {
        let found = of(&expression);
        assert_eq!(
            source_of(found),
            Some(source),
            "{:.60}: {found:?}",
            expression
        );
    }
    let bound = format!(
        "{PRELUDE}const LONG = {long};\nexport const out = (props, c) => __mark(LONG + props.html);\n"
    );
    assert_eq!(source_of(of_source(&bound)), Some(Source::Member));
    // A `const` whose initializer is not a text written in place is not folded: unknown, with
    // the leaf.
    let computed = format!(
        "{PRELUDE}const LONG = {long} + f(0);\nexport const out = (props, c) => __mark(LONG);\n"
    );
    let found = of_source(&computed);
    assert!(
        matches!(
            found,
            Written::Unknown(Unwritten::Unfolded { .. }) | Written::Dynamic { .. }
        ),
        "{found:?}"
    );
}

#[test]
fn linear_in_the_expression() {
    scaling::assert_linear(
        "written: a chain of choices",
        50,
        |n| {
            let chain: String = (0..n)
                .map(|i| format!("c === {i} ? ICONS.home : "))
                .collect();
            format!("{chain}props.html")
        },
        |expression| source_of(of(expression)),
    );
}

#[test]
fn linear_in_an_unfolded_chain() {
    // A `+` chain the constants do not fold (its first operand too long to hold), left- and
    // right-nested, ending in a dynamic operand and in none; operands of one width, so the
    // input grows as n. From n = 10 too: the right-nested constant one folds each suffix,
    // kept by node, which was copied whole up to 256 bytes (#87).
    for (name, right, dynamic) in [
        ("left, dynamic", false, true),
        ("right, dynamic", true, true),
        ("left, constant", false, false),
        ("right, constant", true, false),
    ] {
        for size in [10, 50] {
            scaling::assert_linear(
                &format!("written: an unfolded chain ({name})"),
                size,
                |n| {
                    let long = long();
                    let last = if dynamic { "props.html" } else { "H" };
                    if right {
                        let chain: String = (0..n).map(|i| format!("\"{i:03}\" + (")).collect();
                        format!("{long} + ({chain}{last}{})", ")".repeat(n))
                    } else {
                        let chain: String = (0..n).map(|i| format!(" + \"{i:03}\"")).collect();
                        format!("{long}{chain} + {last}")
                    }
                },
                |expression| of(expression),
            );
        }
    }
    scaling::assert_linear(
        "written: an array literal read once",
        50,
        |n| {
            let items: String = (0..n).map(|i| format!("\"<b>{i}</b>\", ")).collect();
            format!("[{items}][props.i]")
        },
        |expression| of(expression),
    );
}
