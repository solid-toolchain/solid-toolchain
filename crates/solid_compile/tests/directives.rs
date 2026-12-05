//! `transform_directives` behaviour the differential harness cannot see: what goes to stderr.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use solid_compile::{DirectivesOptions, Severity, transform_directives};

fn options(client: bool, dev: bool) -> DirectivesOptions<'static> {
    DirectivesOptions {
        filename: Some("/project/src/eval.ts"),
        root: Some("/project"),
        client,
        dev,
        directive: None,
        source_map: false,
        register: None,
        create: None,
    }
}

const EVAL: &str = r#"
import { secret } from "./server-only";
export const run = async () => { "use server"; return secret; };
export const evaluate = (code: string) => eval(code);
"#;

/// The legacy pass printed this line with `eprintln!`; the host prints the warning the same way.
#[test]
fn a_direct_eval_skips_removal_with_a_warning_in_development() {
    let output = transform_directives(EVAL, &options(true, true)).unwrap();
    let warnings: Vec<_> = output
        .diagnostics
        .iter()
        .map(|d| (d.severity, d.message.as_str()))
        .collect();
    assert_eq!(
        warnings,
        [(
            Severity::Warning,
            "server-functions: skipping dead-code elimination for this module because it contains a direct eval() call"
        )]
    );
    assert!(output.code.contains("./server-only"), "{}", output.code);
}

#[test]
fn production_and_server_builds_do_not_warn() {
    for (client, dev) in [(true, false), (false, true), (false, false)] {
        let output = transform_directives(EVAL, &options(client, dev)).unwrap();
        assert!(output.diagnostics.is_empty(), "client={client} dev={dev}");
    }
}

/// Removal needs orphans: a function that referenced nothing frees nothing, so no warning.
#[test]
fn nothing_to_remove_means_no_warning() {
    let source = r#"export const ping = async () => { "use server"; }; eval("1");"#;
    let output = transform_directives(source, &options(true, true)).unwrap();
    assert!(output.diagnostics.is_empty());
}

#[test]
fn a_filename_is_required() {
    let options = DirectivesOptions {
        filename: None,
        ..options(false, false)
    };
    let error = transform_directives("", &options).err().unwrap();
    assert_eq!(
        error.message,
        "transformDirectives requires a `filename` option (function IDs hash the file path)"
    );
}

/// n exports along one alias chain in a directive file: the export trace answers each name
/// once, so the server build is linear in n (PR #13 r2 B1: each export re-walked its chain).
#[test]
fn an_alias_chain_of_exports_is_linear() {
    scaling::assert_linear(
        "transform_directives alias chain",
        500,
        |n| {
            let mut source =
                String::from("\"use server\";\nexport async function a0() { return 0; }\n");
            for i in 1..=n {
                source.push_str(&format!("const a{i} = a{};\n", i - 1));
            }
            let names: Vec<String> = (1..=n).map(|i| format!("a{i}")).collect();
            source + &format!("export {{ {} }};\n", names.join(", "))
        },
        |source| {
            let output = transform_directives(source, &options(false, false)).unwrap();
            assert!(output.diagnostics.is_empty());
            output.code.len()
        },
    );
}

/// Both builds of `source` (with a `.js` name: no TypeScript), each free of early errors (a
/// name declared twice, a `const` read before it is declared is not one: the runtime half is
/// `solid_equiv`'s `tests/server_bubbling.rs`).
fn both_builds(source: &str) -> [String; 2] {
    [false, true].map(|client| {
        let options = DirectivesOptions {
            filename: Some("/project/src/module.js"),
            ..options(client, false)
        };
        let code = transform_directives(source, &options)
            .unwrap_or_else(|error| panic!("{}: {source}", error.message))
            .code;
        let allocator = oxc_allocator::Allocator::default();
        let parsed =
            oxc_parser::Parser::new(&allocator, &code, oxc_span::SourceType::mjs()).parse();
        assert!(
            parsed.diagnostics.is_empty(),
            "{:?}\n{code}",
            parsed.diagnostics
        );
        let checked = oxc_semantic::SemanticBuilder::new()
            .with_check_syntax_error(true)
            .build(&parsed.program);
        assert!(
            checked.diagnostics.is_empty(),
            "{:?}\n{code}",
            checked.diagnostics
        );
        code
    })
}

/// #74: a function declared in a `switch` case belongs to the whole `switch` block: another
/// case may call it. Bubbled into a `const` at the top of its own case, a call from another
/// case met it uninitialized. It stays a declaration.
#[test]
fn a_function_declared_in_a_case_stays_a_declaration() {
    let source = "export function run(n) {\n  switch (n) { case 0: return f(); case 1: function f() { return 1; } }\n}\nexport const s = async () => { \"use server\"; return 1; };\n";
    for code in both_builds(source) {
        assert!(!code.contains("const f ="), "{code}");
        assert!(code.contains("case 1: function f() {"), "{code}");
    }
}

/// A server function declared in a case is extracted, and its reference (module bindings
/// only) is hoisted into a block around the `switch`, where every case reads it.
#[test]
fn a_server_function_declared_in_a_case_is_hoisted_above_the_switch() {
    let source = "export function pick(n) {\n  switch (n) {\n    case 0: return save;\n    case 1: async function save() { \"use server\"; return 1; }\n    default: return save;\n  }\n}\n";
    for code in both_builds(source) {
        let reference = code
            .find("let save = createServerReference_1(")
            .expect(&code);
        let switch = code.find("switch (n)").expect(&code);
        assert!(reference < switch, "{code}");
        assert!(!code.contains("\"use server\""), "{code}");
    }
}

/// A case's function binding is writable: the server function's reference is hoisted as a
/// `let`, so a case that assigns the name before its declaration's case runs keeps working.
#[test]
fn a_case_binding_hoisted_above_the_switch_stays_writable() {
    let source = "export function run(n) {\n  switch (n) {\n    case 0: save = () => 2; return save();\n    case 1: async function save() { \"use server\"; return 1; }\n    default: return save;\n  }\n}\n";
    for code in both_builds(source) {
        assert!(
            code.contains("let save = createServerReference_1("),
            "{code}"
        );
        assert!(!code.contains("const save"), "{code}");
    }
}

/// A discriminant that refers to `eval` (direct, or indirect: `(0, eval)`) may read the scope
/// around the `switch` by a name no identifier spells: a `let` hoisted above the `switch`
/// (`eval("save")`), or a binding generated for the discriminant (`eval("typeof
/// discriminant_1")`, `"undefined"` as written; a TDZ error, or `"number"` from a case, with
/// one). The `switch` is bubbled as the reference transform does: no binding, the server
/// function a `const` at the top of its own case.
#[test]
fn a_discriminant_that_refers_to_eval_is_left_to_plain_bubbling() {
    let sources = [
        "const save = 0;\nexport function run() {\n  switch (eval(\"save\")) {\n    case 0: return \"outer\";\n    default: async function save() { \"use server\"; } return \"inner\";\n  }\n}\n",
        "export function run() {\n  switch (eval(\"typeof discriminant_1\")) {\n    case \"undefined\": return \"outer\";\n    default: async function save() { \"use server\"; }\n  }\n}\n",
        "export function run() {\n  switch ((0, eval)(\"0\")) {\n    case 0: return eval(\"typeof discriminant_1\");\n    default: async function save() { \"use server\"; }\n  }\n}\n",
    ];
    for source in sources {
        for code in both_builds(source) {
            assert!(!code.contains("discriminant_1 ="), "{code}");
            assert!(!code.contains("let save"), "{code}");
            let case = code.find("default:").expect(&code);
            let reference = code
                .find("const save = createServerReference_1(")
                .expect(&code);
            assert!(case < reference, "{code}");
            assert!(
                code.contains("const save = createServerReference_1("),
                "{code}"
            );
        }
    }
}

/// A discriminant that names a hoisted function is evaluated into a generated binding, which a
/// direct `eval` in a case could read (`"undefined"` as written): with one there, the `switch`
/// is bubbled as the reference transform does.
#[test]
fn a_discriminant_naming_a_hoisted_function_beside_an_eval_is_left_to_plain_bubbling() {
    let source = "const save = 0;\nexport function run() {\n  switch (save) {\n    case 0: return eval(\"typeof discriminant_1\");\n    default: async function save() { \"use server\"; }\n  }\n}\n";
    for code in both_builds(source) {
        assert!(!code.contains("discriminant_1 ="), "{code}");
        assert!(code.contains("switch (save)"), "{code}");
        assert!(
            code.contains("default: const save = createServerReference_1("),
            "{code}"
        );
    }
}

/// Sloppy code may declare a name twice in a `switch` block; the last declaration is its
/// binding, and one left in a case would shadow a `let` hoisted above the `switch` (the call
/// dispatched to the other function). Where a server function's name is declared twice in the
/// cases, the `switch` is bubbled as the reference transform does: each declaration a `const`
/// at the top of its case, which fails at load (duplicate `const`) instead of dispatching
/// wrong. Keeping the source's behavior there is #177.
#[test]
fn a_server_function_named_twice_in_the_cases_is_left_to_plain_bubbling() {
    let source = "function run() {\n  switch (0) {\n    case 0: return save();\n    case 1: function save() { return 1; }\n    case 2: function save() { \"use server\"; return 2; }\n  }\n}\n";
    for client in [false, true] {
        let options = DirectivesOptions {
            filename: Some("/project/src/module.js"),
            ..options(client, false)
        };
        let code = transform_directives(source, &options)
            .unwrap_or_else(|error| panic!("{}: {source}", error.message))
            .code;
        assert!(!code.contains("let save"), "{code}");
        assert!(
            code.contains("case 1: const save = function save()"),
            "{code}"
        );
        assert!(
            code.contains("case 2: const save = createServerReference_1("),
            "{code}"
        );
    }
}

/// A discriminant that reads a name hoisted above the `switch` reads the outer binding, as
/// written: it is evaluated first, outside the block that declares the hoisted one.
#[test]
fn a_discriminant_keeps_reading_the_outer_binding() {
    let source = "const save = 5;\nexport function pick(n) {\n  switch (save + n) {\n    case 6: async function save() { \"use server\"; return 1; }\n    default: return save;\n  }\n}\n";
    for code in both_builds(source) {
        let discriminant = code.find("const discriminant_1 = save + n;").expect(&code);
        let reference = code
            .find("let save = createServerReference_1(")
            .expect(&code);
        assert!(discriminant < reference, "{code}");
        assert!(code.contains("switch (discriminant_1)"), "{code}");
    }
}

/// #89 N3: a function declaration whose name a `var`, a parameter or another declaration of
/// its function also binds stays a declaration (a `const` beside them is a syntax error); a
/// server function there is extracted as a `var` (the last declaration of the name), or bound
/// to nothing (one a later declaration overrides).
#[test]
fn a_name_bound_twice_keeps_its_declarations() {
    let source = "export function outer() {\n  var f = 1;\n  function f() { return 2; }\n  return f;\n}\nexport function param(save) {\n  async function save() { \"use server\"; return 1; }\n  return save;\n}\nexport function last() {\n  function act() { return 2; }\n  async function act() { \"use server\"; return 3; }\n  return act;\n}\nexport function overridden() {\n  async function act() { \"use server\"; return 1; }\n  function act() { return 2; }\n  return act;\n}\n";
    for code in both_builds(source) {
        assert!(!code.contains("const f ="), "{code}");
        assert!(!code.contains("const act ="), "{code}");
        assert!(
            code.contains("var save = createServerReference_1("),
            "{code}"
        );
        assert!(
            code.contains("var act = createServerReference_1("),
            "{code}"
        );
        // The overridden server function: extracted, its reference bound to nothing.
        assert!(code.contains("\n\tcreateServerReference_1("), "{code}");
    }
}

/// #89 N2: TypeScript erases an ambient declaration and a type, so neither is an export of a
/// module-level directive file: nothing registers them, and they are no error.
#[test]
fn erased_exports_are_not_registered() {
    let source = "\"use server\";\nexport declare const x = 1;\nexport declare function g(): void;\ninterface Shape { n: number }\ntype Alias = Shape;\nexport { Shape, type Alias as A };\nexport default interface Props {}\nexport async function real() { return 1; }\n";
    for client in [false, true] {
        let output = transform_directives(source, &options(client, false))
            .unwrap_or_else(|error| panic!("{}", error.message));
        assert!(!output.code.contains("\"x-"), "{}", output.code);
        assert!(output.code.contains("\"real-"), "{}", output.code);
    }
    // A merged class and interface export the class: still an error, as a class export is.
    let class = "\"use server\";\ninterface C { n: number }\nclass C {}\nexport { C };\n";
    assert!(transform_directives(class, &options(false, false)).is_err());
    // A type-only specifier is erased even where the name is a value: nothing registers it.
    let specifier = "\"use server\";\nconst n = 1;\nexport { type n };\nexport async function real() { return 1; }\n";
    for client in [false, true] {
        let output = transform_directives(specifier, &options(client, false))
            .unwrap_or_else(|error| panic!("{}", error.message));
        assert!(!output.code.contains("\"n-"), "{}", output.code);
        assert!(output.code.contains("\"real-"), "{}", output.code);
    }
    // An ambient value exported by name is a value TypeScript keeps: no binding to register.
    let ambient = "\"use server\";\ndeclare const y: () => void;\nexport { y };\n";
    assert!(transform_directives(ambient, &options(false, false)).is_err());
}

/// A type merged with a module-scoped `var` declared in a nested statement exports the `var`
/// (TypeScript keeps the export), which the trace cannot reach: still the unsupported-binding
/// error, never an export dropped from the client build.
#[test]
fn a_type_merged_with_a_nested_var_is_still_an_error() {
    for merged in [
        "\"use server\";\ntype run = number;\nif (true) { var run = async () => 7; }\nexport { run };\n",
        "\"use server\";\ninterface run { n: number }\nfor (var run of [async () => 7]) {}\nexport { run };\n",
        "\"use server\";\nimport type { run } from \"./types\";\ntry { var run = async () => 7; } finally {}\nexport { run };\n",
    ] {
        for client in [false, true] {
            let error = transform_directives(merged, &options(client, false))
                .err()
                .unwrap_or_else(|| panic!("accepted: {merged}"));
            assert!(error.message.contains("run"), "{}", error.message);
        }
    }
}

/// sol-pr13 P2, kept for #89: a JSX compile with the checks leaves a method's directive to the
/// server-function pass. A compile host attests nothing about that pass: a bare `transform`
/// defaults `serverDirective` without running `transformDirectives` (the directive does
/// nothing there, and the module runs as written), and where the pass runs (the Vite plugin)
/// it rejects the module before the JSX compile sees it.
#[test]
fn a_transform_with_checks_leaves_a_method_directive_to_the_pass() {
    use solid_compile::{DomOptions, Generate, TransformOptions, check::RuleSetting};
    let built_ins = solid_compile::default_built_ins();
    let options = TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("input.jsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins: &built_ins,
        lower_show: true,
        generate: Generate::Dom(DomOptions {
            module_name: "@solidjs/web",
            hydratable: false,
            context_to_custom_elements: true,
            omit_quotes: true,
            omit_attribute_spacing: true,
            inline_styles: true,
            omit_nested_closing_tags: false,
            omit_last_closing_tag: true,
            validate: true,
            wrap_conditionals: true,
            effect_wrapper: Some("effect"),
            dev: false,
            delegate_events: true,
            delegated_events: &[],
            memo_wrapper: Some("memo"),
            binding_names: false,
            location_base: None,
            component_names: false,
        }),
        passes: Default::default(),
    };
    let rules = [RuleSetting::new(
        solid_compile::check::rule("solid/valid-use-server").expect("the rule"),
        Severity::Warning,
    )];
    let source =
        "export const api = {\n  async read() {\n    \"use server\";\n    return 42;\n  },\n};\n";
    let output = solid_compile::transform_with_checks(source, &options, None, &rules).unwrap();
    let codes: Vec<_> = output.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.is_empty(), "{codes:?}");
}

/// n functions declared in `switch` cases (half of them server functions, hoisted above the
/// `switch`) and n names bound twice in one function body (a `var` in a nested block and a
/// declaration each, with server functions among them): each list is planned once and each
/// var scope's statements read once, so both builds are linear in n.
#[test]
fn switch_cases_and_names_bound_twice_are_linear() {
    let build = |n: usize| {
        let mut cases = String::new();
        let mut body = String::new();
        for i in 0..n {
            let directive = if i % 2 == 0 { "\"use server\"; " } else { "" };
            cases.push_str(&format!(
                "case {i}: async function c{i}() {{ {directive}return {i}; }}\n"
            ));
            body.push_str(&format!(
                "if (n) {{ var b{i} = {i}; }}\nasync function b{i}() {{ {directive}return {i}; }}\n"
            ));
        }
        format!(
            "export function pick(n) {{\nswitch (n) {{\n{cases}}}\n}}\nexport function bound(n) {{\n{body}return n;\n}}\n"
        )
    };
    for client in [false, true] {
        scaling::assert_linear(
            "transform_directives switch cases and names bound twice",
            200,
            build,
            |source| {
                let output = transform_directives(source, &options(client, false)).unwrap();
                output.code.len()
            },
        );
    }
}
