//! Constants folded once (`solid_semantic::values`): exactness against Node on generated
//! expressions, the confident core's edges (opaque modules, shadowing, reads before the
//! declaration, sources) and adversarial cost inputs.

use std::fmt::Write as _;

use oxc_allocator::Allocator;
use oxc_ast::ast::{BindingPattern, Expression, VariableDeclarator};
use oxc_ast_visit::{Visit, walk};
use solid_kernel::Document;
use solid_semantic::values::{Const, Outside, Source, Value, Values};
use solid_semantic::{Import, Imports, Scoping, build_scoping};

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

/// The facts of `source`, an ES module unless `script`, and the answers for the `const`s whose
/// names start with `q` (by name, asked through [`Values::of`] on the initializer and through
/// [`Values::binding`]).
struct Answers {
    values: Values,
    asked: Vec<(String, Value, Option<Value>)>,
}

impl Answers {
    fn get(&self, name: &str) -> &Value {
        &self
            .asked
            .iter()
            .find(|(asked, ..)| asked == name)
            .unwrap_or_else(|| panic!("no const {name}"))
            .1
    }

    fn binding(&self, name: &str) -> Option<&Value> {
        self.asked
            .iter()
            .find(|(asked, ..)| asked == name)
            .unwrap_or_else(|| panic!("no const {name}"))
            .2
            .as_ref()
    }
}

fn module(source: &str) -> Answers {
    answers(&format!("{source}\nexport {{}};"), "test.tsx", None)
}

fn answers(source: &str, path: &str, imported: Option<&dyn Outside>) -> Answers {
    answers_compiled(source, path, imported, false)
}

/// [`answers`], `solid_jsx` saying whether Solid's JSX transform compiles the module.
fn answers_compiled(
    source: &str,
    path: &str,
    imported: Option<&dyn Outside>,
    solid_jsx: bool,
) -> Answers {
    let allocator = Allocator::default();
    let document = Document::new(source, path);
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let values = Values::find(&module.program, &scoping, &imports, imported, solid_jsx);
    let mut ask = Ask {
        values: &values,
        scoping: &scoping,
        asked: Vec::new(),
    };
    ask.visit_program(&module.program);
    let asked = ask.asked;
    Answers { values, asked }
}

struct Ask<'v> {
    values: &'v Values,
    scoping: &'v solid_semantic::Scoping,
    asked: Vec<(String, Value, Option<Value>)>,
}

impl<'a> Visit<'a> for Ask<'_> {
    fn visit_expression(&mut self, expression: &Expression<'a>) {
        // Iterate down binary chains: the adversarial inputs are deep.
        let mut current = expression;
        let mut rights = Vec::new();
        while let Expression::BinaryExpression(binary) = current {
            rights.push(&binary.right);
            current = &binary.left;
        }
        walk::walk_expression(self, current);
        while let Some(right) = rights.pop() {
            self.visit_expression(right);
        }
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let BindingPattern::BindingIdentifier(id) = &declarator.id
            && id.name.starts_with('q')
            && let Some(init) = &declarator.init
        {
            let value = self.values.of(self.scoping, init);
            // Asked twice: the second answer comes from memory and is the same.
            assert_eq!(self.values.of(self.scoping, init), value);
            let binding = self.values.binding(id.symbol_id.get().unwrap());
            self.asked.push((id.name.to_string(), value, binding));
        }
        walk::walk_variable_declarator(self, declarator);
    }
}

fn string(text: &str) -> Value {
    Value::Known(Const::String(text.into()))
}

fn number(value: f64) -> Value {
    Value::Known(Const::Number(value))
}

// ---------------------------------------------------------------------------------------------
// The confident core.

#[test]
fn literals_operators_and_coercions_fold() {
    let answers = module(
        r#"
        const unit = "px";
        const width = 10;
        const q1 = width * 2 + unit;
        const q2 = `${width}${unit}` as const;
        const q3 = 1 + true + "x" + null + undefined;
        const q4 = "5" * "2" - " 0x10 ";
        const q5 = typeof null + typeof (() => 1) + typeof {} + typeof undefined;
        const q6 = "abc" < "abd" && "b" > "a" && 2 < "10" && !(NaN <= NaN);
        const q7 = null == undefined && null !== undefined && 0 == "" && "1" == true;
        const q8 = -1 >>> 0;
        const q9 = 1 << 33 | 5 & 3 ^ ~7;
        const q10 = 0.1 + 0.2;
        const q11 = 1e21 + "";
        const q12 = (-0).toString;
        const q13 = "a😀".length;
        const q14 = (1, 2, "last");
        const q15 = 2 ** 10;
        const q16 = 2 ** 0.5;
        const q17 = void f();
        const q18 = {} || "x";
        const q19 = "" ?? "y";
        const q20 = null ?? width;
        const q21 = 7 % -3;
        const q22 = +"  1e3\n";
        const q23 = +"1_000";
        const q24 = Infinity - Infinity;
        "#,
    );
    assert_eq!(answers.get("q1"), &string("20px"));
    assert_eq!(answers.get("q2"), &string("10px"));
    assert_eq!(answers.get("q3"), &string("2xnullundefined"));
    assert_eq!(answers.get("q4"), &number(-6.0));
    assert_eq!(answers.get("q5"), &string("objectfunctionobjectundefined"));
    assert_eq!(answers.get("q6"), &Value::Known(Const::Bool(true)));
    assert_eq!(answers.get("q7"), &Value::Known(Const::Bool(true)));
    assert_eq!(answers.get("q8"), &number(4294967295.0));
    assert_eq!(answers.get("q9"), &number(f64::from(2 | 5 & 3 ^ !7)));
    assert_eq!(answers.get("q10"), &number(0.1 + 0.2));
    assert_eq!(answers.get("q11"), &string("1e+21"));
    assert_eq!(answers.get("q12"), &Value::Dynamic(Source::Member));
    assert_eq!(answers.get("q13"), &number(3.0));
    assert_eq!(answers.get("q14"), &string("last"));
    assert_eq!(answers.get("q15"), &number(1024.0));
    // `Math.pow` is not correctly rounded: not folded.
    assert_eq!(answers.get("q16"), &Value::Unknown);
    assert_eq!(answers.get("q17"), &Value::Known(Const::Undefined));
    assert_eq!(answers.get("q18"), &Value::Dynamic(Source::Object));
    assert_eq!(answers.get("q19"), &string(""));
    assert_eq!(answers.get("q20"), &number(10.0));
    assert_eq!(answers.get("q21"), &number(1.0));
    assert_eq!(answers.get("q22"), &number(1000.0));
    assert!(matches!(answers.get("q23"), Value::Known(Const::Number(n)) if n.is_nan()));
    assert!(matches!(answers.get("q24"), Value::Known(Const::Number(n)) if n.is_nan()));
}

#[test]
fn undecided_conditions_give_one_of() {
    let answers = module(
        r#"
        let flag = Math.random() > 0.5;
        const q1 = flag ? "on" : "off";
        const q2 = (flag ? 1 : 2) + (flag ? 10 : 20);
        const q3 = (flag ? 1 : 2) + (flag ? 10 : 20) + (flag ? 100 : 200);
        const q4 = !flag;
        const q5 = flag < 3;
        const q6 = flag && "yes";
        const q7 = flag ? "a" : flag;
        const q8 = "k" in globalThis;
        "#,
    );
    let one_of = |value: &Value| {
        let mut values: Vec<String> = value
            .candidates()
            .unwrap_or_else(|| panic!("{value:?}"))
            .iter()
            .map(Const::to_js_string)
            .collect();
        values.sort();
        values
    };
    assert_eq!(one_of(answers.get("q1")), ["off", "on"]);
    assert_eq!(one_of(answers.get("q2")), ["11", "12", "21", "22"]);
    // Eight values: more than a `OneOf` holds.
    assert_eq!(answers.get("q3"), &Value::Dynamic(Source::Choice));
    assert_eq!(one_of(answers.get("q4")), ["false", "true"]);
    assert_eq!(one_of(answers.get("q5")), ["false", "true"]);
    assert_eq!(answers.get("q6"), &Value::Dynamic(Source::Binding));
    assert_eq!(answers.get("q7"), &Value::Dynamic(Source::Binding));
    assert_eq!(one_of(answers.get("q8")), ["false", "true"]);
    assert_eq!(answers.get("q1").truthy(), Some(true));
}

#[test]
fn sources_of_dynamic_values() {
    let answers = module(
        r#"
        import { mode } from "./config";
        let count = 0;
        var legacy = "v";
        const [first] = ["x"];
        function component(props, ...rest) {
            const q1 = props;
            const q2 = rest;
            const q3 = props.title;
            const q4 = props.render();
            const q5 = this;
            const q6 = count;
            const q7 = legacy + "!";
            const q8 = first;
            const q9 = mode;
            const q10 = globalValue;
            const q11 = <div />;
            const q12 = props.a + props.b();
            const q13 = new Date();
            const q14 = count++;
            const q15 = import.meta;
        }
        async function* later() {
            const q16 = await 1;
            const q17 = yield 1;
        }
        "#,
    );
    use Source as S;
    for (name, source) in [
        ("q1", S::Parameter),
        ("q2", S::Parameter),
        ("q3", S::Member),
        ("q4", S::Call),
        ("q5", S::This),
        ("q6", S::Binding),
        ("q7", S::Binding),
        ("q8", S::Binding),
        ("q9", S::Import),
        ("q10", S::Global),
        ("q11", S::Jsx),
        ("q12", S::Mixed),
        ("q13", S::Call),
        ("q14", S::Assignment),
        ("q15", S::Meta),
        ("q16", S::Await),
        ("q17", S::Yield),
    ] {
        assert_eq!(answers.get(name), &Value::Dynamic(source), "{name}");
    }
}

#[test]
fn const_bindings_fold_once_by_symbol() {
    let answers = module(
        r#"
        const base = "btn";
        const sized = base + "-lg";
        const q1 = sized;
        function view() {
            // A read in a function sees the value whenever it reads one.
            const q2 = later + "!";
            return q2;
        }
        const later = "L";
        const q3 = written;
        const written = 1;
        namespace N { export const inner = 1; const q4 = inner; }
        declare const ambient: string;
        const q5 = ambient;
        const { destructured } = { destructured: 1 };
        const q6 = destructured;
        "#,
    );
    assert_eq!(answers.get("q1"), &string("btn-lg"));
    assert_eq!(answers.binding("q1"), Some(&string("btn-lg")));
    assert_eq!(answers.get("q2"), &string("L!"));
    assert_eq!(answers.binding("q2"), Some(&string("L!")));
    // Read before its declaration, no function between: it can only throw.
    assert_eq!(answers.get("q3"), &Value::Unknown);
    // A namespace's `const` is a property of the namespace object.
    assert_eq!(answers.get("q4"), &Value::Dynamic(Source::Binding));
    assert_eq!(answers.get("q5"), &Value::Dynamic(Source::Binding));
    assert_eq!(answers.get("q6"), &Value::Dynamic(Source::Binding));
}

#[test]
fn reads_before_the_declaration_are_unknown() {
    let answers = module(
        r#"
        const q1 = q1 + 1;
        const q2 = early;
        const early = "e";
        use(late);
        const late = 1;
        const q3 = late;
        const q4 = [1].map(() => after)[0];
        const after = 2;
        switch (Math.random()) {
            case 0:
                const skipped = "s";
            case 1: {
                const q5 = skipped;
            }
        }
        const q6 = (() => cycle)();
        const cycle = 3;
        const a = 1, q7 = a + 1;
        "#,
    );
    assert_eq!(answers.get("q1"), &Value::Unknown);
    assert_eq!(answers.binding("q1"), Some(&Value::Unknown));
    assert_eq!(answers.get("q2"), &Value::Unknown);
    // `use(late)` reads early; this read is after the declaration.
    assert_eq!(answers.get("q3"), &number(1.0));
    assert_eq!(answers.get("q4"), &Value::Dynamic(Source::Member));
    // A jump to a later case skips the declaration.
    assert_eq!(answers.get("q5"), &Value::Unknown);
    assert_eq!(answers.get("q6"), &Value::Dynamic(Source::Call));
    assert_eq!(answers.get("q7"), &number(2.0));
}

#[test]
fn shadowed_globals_are_bindings() {
    let answers = module(
        r#"
        function f(NaN, Infinity) {
            const undefined = "u";
            const q1 = undefined;
            const q2 = NaN;
            const q3 = Infinity;
            const q4 = typeof undefined;
        }
        const q5 = NaN;
        const q6 = undefined;
        "#,
    );
    assert_eq!(answers.get("q1"), &string("u"));
    assert_eq!(answers.get("q2"), &Value::Dynamic(Source::Parameter));
    assert_eq!(answers.get("q3"), &Value::Dynamic(Source::Parameter));
    assert_eq!(answers.get("q4"), &string("string"));
    assert!(matches!(answers.get("q5"), Value::Known(Const::Number(n)) if n.is_nan()));
    assert_eq!(answers.get("q6"), &Value::Known(Const::Undefined));
}

#[test]
fn opaque_modules_answer_unknown() {
    // A direct eval reaches any binding; whatever binds `eval`.
    for source in [
        "const q1 = 1; eval('');\nexport {};",
        "const q1 = 1; function f(eval) { eval('') }\nexport {};",
        "const q1 = 1; const e = eval;\nexport {};",
    ] {
        let answers = answers(source, "test.ts", None);
        assert!(answers.values.opaque(), "{source}");
        assert_eq!(answers.get("q1"), &Value::Unknown, "{source}");
        assert_eq!(answers.binding("q1"), None, "{source}");
    }
    // A classic script shares its bindings with every other script.
    let answers = answers("const q1 = 1;", "test.js", None);
    assert!(answers.values.opaque());
    assert_eq!(answers.get("q1"), &Value::Unknown);
    let answers = answers_script_with();
    assert!(answers.values.opaque());
}

/// A possible classic script Solid's transform compiles into an ES module
/// (`solid_semantic::script::compiled_module`): a native element (every generate mode imports
/// its helper), no `with`, no function a sloppy block also binds in its function.
#[test]
fn a_script_solid_compiles_into_a_module_folds() {
    for (path, source) in [
        ("test.jsx", "const q1 = \"a\";\nconst v = <p />;"),
        (
            "test.tsx",
            "const q1 = \"a\";\nconst v = <Show><p /></Show>;",
        ),
        (
            "test.tsx",
            "const q1 = \"a\";\nfunction f() { return <svg:g />; }",
        ),
        (
            "test.jsx",
            "\"use strict\";\nconst q1 = \"a\";\n{ function f() {} }\nconst v = <p />;",
        ),
    ] {
        let answers = answers_compiled(source, path, None, true);
        assert!(!answers.values.opaque(), "{source}");
        assert_eq!(answers.get("q1"), &string("a"), "{source}");
        // Not where the host does not attest Solid's transform.
        assert!(
            answers_compiled(source, path, None, false).values.opaque(),
            "{source}"
        );
    }
    for (path, source) in [
        // A component's element: the server build calls it inline, no import.
        ("test.tsx", "const q1 = \"a\";\nconst v = <Comp />;"),
        ("test.tsx", "const q1 = \"a\";\nconst v = <a.b />;"),
        // A fragment's: no helper.
        ("test.tsx", "const q1 = \"a\";\nconst v = <>a{1}</>;"),
        // No JSX.
        ("test.tsx", "const q1 = \"a\";"),
        ("test.js", "const q1 = \"a\";"),
        // Scopes built for a script that are not the module's.
        (
            "test.jsx",
            "const q1 = \"a\";\nwith (o) {}\nconst v = <p />;",
        ),
        (
            "test.jsx",
            "const q1 = \"a\";\n{ function f() {} }\nconst v = <p />;",
        ),
        (
            "test.tsx",
            "const q1 = \"a\";\nswitch (x) { case 1: function f() {} }\nconst v = <p />;",
        ),
        // Text the script grammar reads apart from the module grammar
        // (`solid_semantic::script::read_apart`): an HTML-like comment, `await` as a name.
        (
            "test.jsx",
            "let y = 1; const q1 = \"a\"\n<!--y ? \"b\" : 0;\nconst v = <p />;",
        ),
        ("test.jsx", "const q1 = \"a\";\n--> note\nconst v = <p />;"),
        (
            "test.tsx",
            "const q1 = \"a\";\nconst t = await + \"\";\nconst v = <p />;",
        ),
        // A direct eval, as anywhere.
        (
            "test.jsx",
            "const q1 = \"a\";\neval(\"\");\nconst v = <p />;",
        ),
    ] {
        let answers = answers_compiled(source, path, None, true);
        assert!(answers.values.opaque(), "{source}");
        assert_eq!(answers.get("q1"), &Value::Unknown, "{source}");
    }
}

fn answers_script_with() -> Answers {
    answers("var o = {}; with (o) { var q1 = 1; }", "test.js", None)
}

#[test]
fn strings_out_of_range_are_unknown() {
    let answers = module(
        r#"
        const lone = "\uD800";
        const q1 = lone;
        const q2 = `${"a"}\uD83D${"b"}`;
        const q3 = 10n;
        const q4 = "x".repeat(10);
        "#,
    );
    assert_eq!(answers.get("q1"), &Value::Unknown);
    assert_eq!(answers.get("q2"), &Value::Unknown);
    assert_eq!(answers.get("q3"), &Value::Unknown);
    assert_eq!(answers.get("q4"), &Value::Dynamic(Source::Call));
}

struct Summaries;

impl Outside for Summaries {
    fn import(&self, import: &Import) -> Option<Value> {
        (&*import.source == "./theme" && import.imported == "accent").then(|| string("#f00"))
    }
}

#[test]
fn imported_values_come_from_the_hook() {
    let source = r#"
        import { accent, other } from "./theme";
        import * as theme from "./theme";
        const q1 = "color:" + accent;
        const q2 = other;
        const q3 = theme;
    "#;
    let with = answers(source, "test.ts", Some(&Summaries));
    assert_eq!(with.get("q1"), &string("color:#f00"));
    assert_eq!(with.get("q2"), &Value::Dynamic(Source::Import));
    assert_eq!(with.get("q3"), &Value::Dynamic(Source::Import));
    let without = answers(source, "test.ts", None);
    assert_eq!(without.get("q1"), &Value::Dynamic(Source::Import));
}

// ---------------------------------------------------------------------------------------------
// Cost.

/// Runs `test` on a thread with a large stack: the parser and the semantic builder recurse on
/// nesting depth (the facts do not), and a test thread's stack is 2 MiB.
fn deep(test: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(test)
        .unwrap()
        .join()
        .unwrap();
}

/// A module of the scaling kit's catalog parsed once, for the life of the test (its allocator
/// leaked), with its scoping and imports.
struct Parsed {
    program: &'static oxc_ast::ast::Program<'static>,
    scoping: Scoping,
    imports: Imports,
}

fn parsed(source: String) -> Parsed {
    let allocator: &'static Allocator = Box::leak(Box::default());
    let source: &'static str = Box::leak(source.into_boxed_str());
    let document = Document::new(source, "test.tsx");
    let module = Box::leak(Box::new(solid_syntax::parse(allocator, &document).unwrap()));
    let scoping = build_scoping(module);
    let imports = Imports::find(&module.program);
    Parsed {
        program: &module.program,
        scoping,
        imports,
    }
}

/// The scaling kit's catalog (`solid_check/tests/support/scaling.rs`): folding the module and
/// answering every top-level binding is linear on every shape (past `MAX_DEPTH`, opaque).
#[test]
fn the_facts_are_linear_on_every_shape() {
    deep(|| {
        for (name, shape) in scaling::shapes::ALL {
            scaling::assert_linear(
                &format!("Values::find, {name}"),
                2_000,
                |n| parsed(shape(n)),
                |module| {
                    let values = Values::find(
                        module.program,
                        &module.scoping,
                        &module.imports,
                        None,
                        false,
                    );
                    let root = module.scoping.root_scope_id();
                    for &symbol in module.scoping.get_bindings(root).values() {
                        std::hint::black_box(values.binding(symbol));
                    }
                },
            );
        }
    });
}

/// Left-nested `+` chains of n operands (strings, numbers, mixed), past the text bound at every
/// size: their text stays unknown, the numbers fold. Counted work (`solid_kernel::work`: the
/// walk, each piece read and each byte copied), never timed.
#[test]
fn wide_concatenations_are_linear() {
    deep(|| {
        scaling::assert_linear(
            "Values, wide concatenations",
            10_000,
            |n| {
                let mut source = String::from("const q1 = \"a\"");
                for _ in 0..n {
                    source.push_str(" + \"a\"");
                }
                source.push_str(";\nconst q2 = 1");
                for _ in 0..n {
                    source.push_str(" + 1");
                }
                source.push_str(";\nconst q3 = \"a\"");
                for index in 0..n {
                    write!(source, " + {}", index % 10).unwrap();
                }
                source.push(';');
                (source, n)
            },
            |(source, n)| {
                let answers = module(source);
                assert_eq!(answers.get("q1"), &Value::Unknown);
                assert_eq!(answers.get("q2"), &number(*n as f64 + 1.0));
                assert_eq!(answers.get("q3"), &Value::Unknown);
            },
        );
        // Under the text bound and short (#87: each prefix's text is kept by node, and was
        // copied whole up to 256 bytes): a string, and a string grown by numbers.
        scaling::assert_linear(
            "Values, short concatenations",
            32,
            |n| {
                format!(
                    "const q1 = \"a\"{};\nconst q2 = \"a\"{};",
                    " + \"a\"".repeat(n),
                    " + 7".repeat(n)
                )
            },
            |source| module(source),
        );
        // Under the bound, it folds.
        let mut source = String::from("const q1 = \"\"");
        for _ in 0..4_000 {
            source.push_str(" + \"ab\"");
        }
        source.push(';');
        let answers = module(&source);
        assert_eq!(answers.get("q1"), &string(&"ab".repeat(4_000)));
    });
}

#[test]
fn long_alias_chains_do_not_recurse() {
    deep(|| {
        // n aliases, in source order and reversed through functions (each read folds a later
        // declaration first). Counted work (`solid_kernel::work`), never timed.
        scaling::assert_linear(
            "Values, long alias chains",
            5_000,
            |n| {
                let mut source = String::from("const a0 = \"x\";\n");
                for index in 1..=n {
                    writeln!(source, "const a{index} = a{};", index - 1).unwrap();
                }
                writeln!(source, "const q1 = a{n} + \"!\";").unwrap();
                source.push_str("function f() { const q2 = b0; }\n");
                for index in 0..n {
                    writeln!(
                        source,
                        "function g{index}() {{ const b{index} = b{}; }}",
                        index + 1
                    )
                    .unwrap();
                }
                writeln!(source, "const b{n} = \"y\";").unwrap();
                source
            },
            |source| {
                let answers = module(source);
                assert_eq!(answers.get("q1"), &string("x!"));
                // `b{index}` is local to `g{index}`: `b0` in `f` is undeclared.
                assert_eq!(answers.get("q2"), &Value::Dynamic(Source::Global));
            },
        );
        // Nested arrows, each folding a later declaration of the scope around it: the
        // innermost read folds the whole chain first, on an explicit stack. Each arrow nests
        // six levels (`MAX_DEPTH`): 160 deep folds, 5,000 deep is opaque.
        let nested = |depth: usize| {
            let mut source = String::new();
            for index in 1..=depth {
                writeln!(source, "const a{index} = () => {{").unwrap();
            }
            writeln!(source, "const q3 = m{};", depth - 1).unwrap();
            for index in (1..=depth).rev() {
                let init = if index >= 2 {
                    format!("m{}", index - 2)
                } else {
                    "0".to_owned()
                };
                writeln!(source, "}}; const m{} = {init};", index - 1).unwrap();
            }
            module(&source)
        };
        assert_eq!(nested(160).get("q3"), &number(0.0));
        let deeper = nested(5_000);
        assert!(deeper.values.opaque());
        assert_eq!(deeper.get("q3"), &Value::Unknown);
    });
}

/// n bindings and a right-nested conditional chain on an undecided test, as deep as the walk
/// descends (`MAX_DEPTH`: `OneOf` widens). Counted work (`solid_kernel::work`), never timed.
#[test]
fn many_bindings_and_conditions_stay_linear() {
    deep(|| {
        scaling::assert_linear(
            "Values, many bindings and a deep conditional",
            10_000,
            |n| {
                let mut source = String::new();
                for index in 0..n {
                    writeln!(
                        source,
                        "const k{index} = {index} % 7 ? \"odd{index}\" : {index};"
                    )
                    .unwrap();
                }
                source.push_str("const q1 = ");
                for index in 0..1_000 {
                    write!(source, "Math.random() ? {index} : ").unwrap();
                }
                write!(source, "0;\nconst q2 = k{};", n - 1).unwrap();
                (source, n - 1)
            },
            |(source, last)| {
                let answers = module(source);
                assert_eq!(answers.get("q1"), &Value::Dynamic(Source::Choice));
                let expected = if last % 7 != 0 {
                    string(&format!("odd{last}"))
                } else {
                    number(*last as f64)
                };
                assert_eq!(answers.get("q2"), &expected);
            },
        );
    });
}

/// Asks every expression of `source`, outermost first, or innermost first when `bottom_up`;
/// the answers, in source pre-order.
fn ask_everything(source: &str, bottom_up: bool) -> Vec<Value> {
    struct All<'v> {
        values: &'v Values,
        scoping: &'v solid_semantic::Scoping,
        bottom_up: bool,
        answers: Vec<Value>,
    }
    impl<'a> Visit<'a> for All<'_> {
        fn visit_expression(&mut self, expression: &Expression<'a>) {
            let at = self.answers.len();
            self.answers.push(Value::Unknown);
            if !self.bottom_up {
                self.answers[at] = self.values.of(self.scoping, expression);
            }
            walk::walk_expression(self, expression);
            if self.bottom_up {
                self.answers[at] = self.values.of(self.scoping, expression);
            }
        }
    }
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let values = Values::find(&module.program, &scoping, &imports, None, false);
    // Every answer `Unknown` would be linear for nothing.
    assert!(!values.opaque());
    let mut all = All {
        values: &values,
        scoping: &scoping,
        bottom_up,
        answers: Vec::new(),
    };
    all.visit_program(&module.program);
    all.answers
}

#[test]
fn asking_every_part_is_linear() {
    deep(|| {
        // Every expression asked, outermost first and innermost first, on a left-nested chain
        // of n operands and on nested conditionals beside n others. Counted work
        // (`solid_kernel::work`), never timed.
        let chain = |operands: usize| {
            // A left-nested chain, every operand and every prefix asked.
            let mut chain = String::from("const q1 = 1");
            for _ in 1..operands {
                chain.push_str(" + 1");
            }
            chain.push_str(";\nexport {};");
            (chain, operands)
        };
        let nested = |operands: usize| {
            // Nested conditionals: undecided (both branches folded), decided (the branch not
            // taken holds the rest), and parenthesized at every level; as deep as the walk
            // descends (`MAX_DEPTH`, two levels each), the rest of the operands beside them.
            let levels = 500;
            let mut nested = String::from("const q1 = ");
            for index in 0..levels {
                write!(nested, "Math.random() ? {index} : (true ? 1 : (").unwrap();
            }
            nested.push('0');
            for _ in 0..levels {
                nested.push_str("))");
            }
            for index in 0..(operands - 2 * levels) / 2 {
                write!(nested, ";\nconst q{index}x = Math.random() ? {index} : 1").unwrap();
            }
            nested.push_str(";\nexport {};");
            (nested, operands)
        };
        for (shape, make) in [
            (
                "a left-nested chain",
                &chain as &dyn Fn(usize) -> (String, usize),
            ),
            ("nested conditionals", &nested),
        ] {
            for bottom_up in [false, true] {
                scaling::assert_linear(
                    &format!("Values, every part asked, {shape}, bottom up: {bottom_up}"),
                    5_000,
                    make,
                    |(source, operands)| {
                        assert!(ask_everything(source, bottom_up).len() >= *operands);
                    },
                );
            }
        }
        // Answers from memory are the answers asked afresh, parts first or whole first.
        let source = "const q1 = (Math.random() ? \"a\" : 1) + (null ?? (2, 3)) + `${typeof {}}` \
                      + (false && x) + (true ? (0, -0) : NaN) + \"ab\".length;\nexport {};";
        let answers = ask_everything(source, false);
        assert_eq!(answers, ask_everything(source, true));
        assert_eq!(
            answers[0],
            Value::OneOf(Box::new([
                Const::String("a3objectfalse02".into()),
                Const::String("4objectfalse02".into())
            ]))
        );
        let answers =
            module("const q1 = (Math.random() ? \"a\" : 1) + (null ?? (2, 3)) + `${typeof {}}`;");
        assert_eq!(
            answers.get("q1"),
            &Value::OneOf(Box::new([
                Const::String("a3object".into()),
                Const::String("4object".into())
            ]))
        );
    });
}

/// A literal past the text bound is never kept: reading it costs nothing however long it is.
/// n uses of a literal of 256·n bytes cost linear work (`solid_kernel::work`: the bytes copied
/// among the rest), never timed; copying it at each use would cost n².
#[test]
fn large_literals_are_unknown_and_cheap() {
    deep(|| {
        let make = |n: usize| {
            let big = "7".repeat(256 * n);
            let mut source = format!("const big = \"{big}\";\nconst big2 = `{big}`;\n");
            source.push_str("const q1 = big;\nconst q2 = big2;\n");
            for index in 0..n {
                writeln!(
                    source,
                    "const r{index} = big.length + (big < big2) + +big + (big === big2) + big2.length;"
                )
                .unwrap();
            }
            let at_bound = "x".repeat(solid_semantic::values::MAX_TEXT);
            writeln!(source, "const q3 = \"{at_bound}\".length;").unwrap();
            writeln!(source, "const q4 = \"{at_bound}y\".length;").unwrap();
            source
        };
        scaling::assert_linear(
            "Values, many uses of a long literal",
            1_000,
            make,
            |source| module(source),
        );
        let answers = module(&make(1_000));
        assert_eq!(answers.get("q1"), &Value::Unknown);
        assert_eq!(answers.get("q2"), &Value::Unknown);
        assert_eq!(
            answers.get("q3"),
            &number(solid_semantic::values::MAX_TEXT as f64)
        );
        assert_eq!(answers.get("q4"), &Value::Unknown);
    });
}

#[test]
fn computed_strings_share_their_parts() {
    // Long enough that every concatenation below is a node sharing its sides, not a copy.
    let filler = "é".repeat(150);
    let spaces = " ".repeat(300);
    let source = format!(
        "declare const u: () => boolean;\n\
         const big = \"{filler}\";\n\
         const sp = \"{spaces}\";\n\
         const qa = big + \"a\";\n\
         const qlength = (big + \"😀\" + big).length;\n\
         const qsame = u() ? big + \"a\" : big + \"\" + \"a\";\n\
         const qtwo = u() ? big + \"a\" : big + \"b\";\n\
         const qequal = (big + \"a\") === (big + \"\" + \"a\");\n\
         const qless = (big + \"a\") < (big + \"b\");\n\
         const qprefix = big < big + \"a\";\n\
         const qnumber = +(sp + \"12\" + sp);\n\
         const qtemplate = `${{big}}-${{1}}-${{big + \"z\"}}`;\n\
         const qtruthy = !(big + \"\");\n\
         const qloose = (big + \"a\") == (big + \"\" + \"a\");\n\
         const qlooseliteral = (big + \"a\") == \"{filler}a\";\n\
         const qliteralloose = \"{filler}a\" == big + \"a\";\n\
         const qlooseself = (big + \"a\") == (big + \"a\");\n\
         const qloosediffer = (big + \"a\") != (big + \"b\");\n\
         const qloosenot = (big + \"a\") != \"{filler}a\";\n\
         const qloosenumeric = (sp + \"1\") == \"1\";\n\
         const qloosenumber = (sp + \"1\") == 1;\n\
         const qlooseturned = (sp + \"1\") == (\"1\" + sp);\n\
         const qlooseoneof = (u() ? big + \"a\" : big + \"b\") == \"{filler}a\";\n"
    );
    let answers = module(&source);
    assert_eq!(answers.get("qa"), &string(&format!("{filler}a")));
    assert_eq!(answers.get("qlength"), &number(302.0));
    assert_eq!(answers.get("qsame"), &string(&format!("{filler}a")));
    assert_eq!(
        answers.get("qtwo"),
        &Value::OneOf(
            vec![
                Const::String(format!("{filler}a").into()),
                Const::String(format!("{filler}b").into())
            ]
            .into()
        )
    );
    assert_eq!(answers.get("qequal"), &Value::Known(Const::Bool(true)));
    assert_eq!(answers.get("qless"), &Value::Known(Const::Bool(true)));
    assert_eq!(answers.get("qprefix"), &Value::Known(Const::Bool(true)));
    assert_eq!(answers.get("qnumber"), &number(12.0));
    assert_eq!(
        answers.get("qtemplate"),
        &string(&format!("{filler}-1-{filler}z"))
    );
    assert_eq!(answers.get("qtruthy"), &Value::Known(Const::Bool(false)));
    // Loose equality compares two strings as strings, whatever their shape.
    for (name, expected) in [
        ("qloose", true),
        ("qlooseliteral", true),
        ("qliteralloose", true),
        ("qlooseself", true),
        ("qloosediffer", true),
        ("qloosenot", false),
        ("qloosenumeric", false),
        ("qloosenumber", true),
        ("qlooseturned", false),
    ] {
        assert_eq!(
            answers.get(name),
            &Value::Known(Const::Bool(expected)),
            "{name}"
        );
    }
    assert_eq!(
        answers.get("qlooseoneof"),
        &Value::OneOf(vec![Const::Bool(true), Const::Bool(false)].into())
    );
    for name in ["qa", "qlength", "qsame", "qtwo", "qtemplate"] {
        assert_eq!(answers.binding(name), Some(answers.get(name)), "{name}");
    }
}

/// The review's shapes: strings grown one character at a time (a piece per part unless small
/// pieces are merged), then compared, deduplicated, converted and measured many times, every
/// expression asked innermost first. Quadratic in a chain's length before; counted work
/// (`solid_kernel::work`: each piece read and each byte copied), never timed.
#[test]
fn strings_of_many_small_parts_cost_their_length() {
    deep(|| {
        // Chains of n one-character parts (under the text bound), each then compared and
        // measured 16 times (each of those costs the string's length). From n = 16 too, short
        // enough for a prefix to be copied whole (#87: a copy is bounded by the part it adds).
        for size in [16, 1_024] {
            scaling::assert_linear(
                "Values, strings of many small parts",
                size,
                |n| {
                    let mut source = String::new();
                    for name in ["s", "s2"] {
                        source.push_str(&format!("const {name} = \"x\""));
                        for _ in 1..n {
                            source.push_str(" + \"x\"");
                        }
                        source.push_str(";\n");
                    }
                    for index in 0..16 {
                        writeln!(
                            source,
                            "const k{index} = s.length + (s < \"z\") + +s + (s === s2) + (s == s2);"
                        )
                        .unwrap();
                    }
                    source.push_str(
                        "const qlength = s.length;\nconst qsame = s == s2;\nexport {};\n",
                    );
                    (source, n)
                },
                |(source, n)| {
                    let answers = module(source);
                    assert_eq!(answers.get("qlength"), &number(*n as f64));
                    assert_eq!(answers.get("qsame"), &Value::Known(Const::Bool(true)));
                },
            );
        }
        // Every expression asked innermost first: each prefix's answer holds its own text, so
        // the answers' size (not their cost per byte) is quadratic in the chain: asked once, at
        // the bound, not counted.
        let mut source = String::from("const s = \"x\"");
        for _ in 1..8_192 {
            source.push_str(" + \"x\"");
        }
        source.push_str(";\nconst qlength = s.length;\nexport {};\n");
        assert!(ask_everything(&source, true).len() > 16_000);
        // Past the cap: a chain grown from a 4,096-byte choice is `Unknown` from where it
        // crosses it.
        let filler = "x".repeat(4096);
        let mut source = format!(
            "declare const u: () => boolean;\n\
             const b = u() ? \"{filler}a\" : u() ? \"{filler}b\" : u() ? \"{filler}c\" : \"{filler}d\";\n"
        );
        for index in 0..4 {
            source.push_str(&format!("const qchain{index} = b"));
            for _ in 0..4_100 {
                source.push_str(" + \"y\"");
            }
            source.push_str(";\n");
        }
        source.push_str("const qlast = qchain3.length;\nexport {};\n");
        assert!(ask_everything(&source, true).len() > 16_000);
        let answers = module(&source);
        // 4,096 + 1 + 4,100 is past the cap: the last parts are `Unknown`.
        assert_eq!(answers.get("qchain0"), &Value::Unknown);
        assert_eq!(answers.get("qlast"), &Value::Unknown);
    });
}

#[test]
fn deep_computed_strings_drop_without_recursion() {
    // A chain of single characters onto a long string (a rope as deep as the chain before
    // small pieces were merged). The parse needs a large stack; dropping the facts must not.
    let (sender, receiver) = std::sync::mpsc::channel();
    deep(move || {
        let mut source = format!("const qr = \"{}\"", "x".repeat(64));
        for _ in 0..8_000 {
            source.push_str(" + \"y\"");
        }
        source.push_str(";\n");
        let answers = module(&source);
        assert_eq!(answers.get("qr"), &xs_then_ys(64, 8_000));
        sender.send(answers.values).unwrap();
    });
    let values = receiver.recv().unwrap();
    std::thread::Builder::new()
        .stack_size(64 << 10)
        .spawn(move || drop(values))
        .unwrap()
        .join()
        .unwrap();
}

fn xs_then_ys(xs: usize, ys: usize) -> Value {
    string(&format!("{}{}", "x".repeat(xs), "y".repeat(ys)))
}

// ---------------------------------------------------------------------------------------------
// Exactness against Node.

/// A deterministic generator of expressions over literals, the module's `const`s, objects and
/// an undecided value.
struct Generator {
    state: u64,
    consts: usize,
    /// The `const`s the expression being generated reads.
    reads: Vec<usize>,
}

impl Generator {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.state ^= self.state >> 12;
        self.state ^= self.state << 25;
        self.state ^= self.state >> 27;
        self.state.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn pick<'s>(&mut self, items: &[&'s str]) -> &'s str {
        items[(self.next() % items.len() as u64) as usize]
    }

    fn leaf(&mut self) -> String {
        const LEAVES: &[&str] = &[
            "0",
            "(-0)",
            "1",
            "2",
            "3",
            "7",
            "(-1)",
            "0.5",
            "1.5",
            "1e21",
            "1e-7",
            "123456789",
            "4294967296",
            "2147483648",
            "0x10",
            "NaN",
            "Infinity",
            "true",
            "false",
            "null",
            "undefined",
            "(void 0)",
            "\"\"",
            "\"0\"",
            "\"1\"",
            "\" 12 \"",
            "\"0x1f\"",
            "\"0b101\"",
            "\"1e3\"",
            "\"abc\"",
            "\"Infinity\"",
            "\"-Infinity\"",
            "\"-0\"",
            "\".5\"",
            "\"5.\"",
            "\"1_0\"",
            "\"\\u00a0 5\\n\"",
            "\"\\u0085 5\"",
            "\"\\ufeff7\"",
            "\"é\"",
            "\"😀\"",
            "\"\\uffff\"",
            "\"a\"",
            "\"b\"",
            "{}",
            "[]",
            "(() => 1)",
            "u()",
            "u()",
        ];
        if self.consts > 0 && self.next().is_multiple_of(4) {
            let read = (self.next() % self.consts as u64) as usize;
            self.reads.push(read);
            return format!("c{read}");
        }
        self.pick(LEAVES).to_owned()
    }

    fn expression(&mut self, depth: u32) -> String {
        if depth == 0 || self.next().is_multiple_of(5) {
            return self.leaf();
        }
        const BINARY: &[&str] = &[
            "+", "+", "+", "-", "*", "/", "%", "**", "|", "&", "^", "<<", ">>", ">>>", "==", "!=",
            "===", "!==", "<", ">", "<=", ">=", "&&", "||", "??",
        ];
        const UNARY: &[&str] = &["!", "-", "+", "~", "typeof ", "void "];
        match self.next() % 13 {
            0 => {
                let operator = self.pick(UNARY);
                format!("({operator}{})", self.expression(depth - 1))
            }
            // Arrays of known items (FACTS2 P): joined, filtered, converted, measured.
            5 => format!(
                "[{}, {}].join({})",
                self.expression(depth - 1),
                self.expression(depth - 1),
                self.expression(depth - 1)
            ),
            6 => format!(
                "[{}, , {}, \" \"].filter(Boolean).join(\" \")",
                self.expression(depth - 1),
                self.expression(depth - 1)
            ),
            7 => format!("String({})", self.expression(depth - 1)),
            8 => format!(
                "(\" \\u00a0\" + {} + \"\\t\").trim()",
                self.expression(depth - 1)
            ),
            9 => format!(
                "`${{[{}, {}]}}` + [{}]",
                self.expression(depth - 1),
                self.expression(depth - 1),
                self.expression(depth - 1)
            ),
            1 => format!(
                "({} ? {} : {})",
                self.expression(depth - 1),
                self.expression(depth - 1),
                self.expression(depth - 1)
            ),
            2 => format!(
                "`${{{}}}-${{{}}}`",
                self.expression(depth - 1),
                self.expression(depth - 1)
            ),
            3 => format!("({}).length", self.expression(depth - 1)),
            4 => format!(
                "({}, {})",
                self.expression(depth - 1),
                self.expression(depth - 1)
            ),
            _ => {
                let operator = self.pick(BINARY);
                format!(
                    "({} {operator} {})",
                    self.expression(depth - 1),
                    self.expression(depth - 1)
                )
            }
        }
    }
}

/// A value as the Node script prints it: its type and its text, strings as code points.
fn printed(value: &Const) -> String {
    match value {
        Const::Undefined => "undefined".to_owned(),
        Const::Null => "null".to_owned(),
        Const::Bool(value) => format!("boolean:{value}"),
        Const::Number(value) if *value == 0.0 && value.is_sign_negative() => "number:-0".to_owned(),
        Const::Number(_) => format!("number:{}", value.to_js_string()),
        Const::String(text) => format!(
            "string:{}",
            text.chars()
                .map(|c| u32::from(c).to_string())
                .collect::<Vec<_>>()
                .join(",")
        ),
        Const::Array(_) => "object".to_owned(),
    }
}

#[test]
fn folds_agree_with_node() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        assert!(std::env::var_os("CI").is_none(), "Node is needed in CI");
        eprintln!("skipped: no node");
        return;
    }
    let mut generator = Generator {
        state: 0x9E37_79B9_7F4A_7C15,
        consts: 0,
        reads: Vec::new(),
    };
    let mut reads: Vec<Vec<usize>> = Vec::new();
    let mut expressions: Vec<String> = Vec::new();
    const COUNT: usize = 4_000;
    // `u()` is undecided: a string or a boolean, varying between calls.
    let mut source = String::from("export {};\nlet flip = 0;\n");
    source.push_str("function u() { flip++; return flip % 3 === 0 ? 'z' : flip % 3 === 1; }\n");
    for index in 0..COUNT {
        let depth = 1 + (generator.next() % 4) as u32;
        let expression = generator.expression(depth);
        writeln!(source, "const c{index} = {expression};").unwrap();
        reads.push(std::mem::take(&mut generator.reads));
        generator.consts = index + 1;
        expressions.push(expression);
    }
    // Node evaluates each in turn, going on past a throw (`null.length`).
    let mut script = source.lines().take(3).collect::<Vec<_>>().join("\n");
    script.push('\n');
    script.push_str("const THROWS = Symbol();\n");
    for (index, expression) in expressions.iter().enumerate() {
        writeln!(
            script,
            "let c{index}; try {{ c{index} = {expression}; }} catch {{ c{index} = THROWS; }}"
        )
        .unwrap();
    }
    script.push_str(
        r#"
const show = (v) =>
  typeof v === "string" ? "string:" + Array.from(v, (c) => c.codePointAt(0)).join(",")
  : typeof v === "number" ? "number:" + (Object.is(v, -0) ? "-0" : String(v))
  : v === THROWS ? "throws"
  : v === undefined ? "undefined"
  : v === null ? "null"
  : typeof v === "boolean" ? "boolean:" + v
  : typeof v;
const out = [];
"#,
    );
    for index in 0..COUNT {
        writeln!(script, "out.push(show(c{index}));").unwrap();
    }
    script.push_str("console.log(out.join('\\n'));\n");
    let directory = std::env::temp_dir().join(format!("solid-values-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("values.mjs");
    std::fs::write(&path, &script).unwrap();
    let output = std::process::Command::new("node")
        .arg(&path)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&directory).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let node: Vec<String> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(node.len(), COUNT);

    // Node evaluated the `const`s in order; the facts answer each by symbol.
    let allocator = Allocator::default();
    let document = Document::new(&source, "values.ts");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let values = Values::find(&module.program, &scoping, &imports, None, false);
    assert!(!values.opaque());
    let symbol = |name: &str| {
        scoping
            .get_root_binding(name.into())
            .unwrap_or_else(|| panic!("{name}"))
    };
    let (mut known, mut one_of, mut other) = (0, 0, 0);
    // A `const` that threw, or reads one that did, has no value to compare (Node goes on with
    // a marker where the module would have stopped).
    let mut threw = vec![false; COUNT];
    for (index, node) in node.iter().enumerate() {
        threw[index] = node == "throws" || reads[index].iter().any(|read| threw[*read]);
    }
    for (index, node) in node.iter().enumerate() {
        let value = values.binding(symbol(&format!("c{index}"))).unwrap();
        let Some(candidates) = value.candidates() else {
            other += 1;
            continue;
        };
        if threw[index] {
            continue;
        }
        let printed: Vec<String> = candidates.iter().map(printed).collect();
        assert!(
            printed.contains(node),
            "c{index}: node {node}, facts {printed:?} ({value:?})\n{}",
            source.lines().nth(index + 3).unwrap()
        );
        if candidates.len() == 1 {
            known += 1;
        } else {
            one_of += 1;
        }
    }
    eprintln!("known {known}, one of {one_of}, not folded {other}");
    // The generator mostly writes foldable expressions: the comparison means something.
    assert!(known > COUNT / 3, "known {known}");
    assert!(one_of > 50, "one of {one_of}");
}

// ---------------------------------------------------------------------------------------------
// Probes against Node: `P(id, expression)` in the modules of `tests/fixtures/values` (computed
// strings across pieces, the copy and piece sizes, the `MAX_TEXT` cap, UTF-16 order and
// length, loose and strict equality; the review's `r3_*` and `r4_pieces`).

/// Asks each probe's argument (`P(id, argument)`), after every expression of the module
/// (innermost first) when `everything`.
struct AskProbes<'v> {
    values: &'v Values,
    scoping: &'v solid_semantic::Scoping,
    everything: bool,
    answers: Vec<(u32, Value)>,
}

impl<'a> Visit<'a> for AskProbes<'_> {
    fn visit_expression(&mut self, expression: &Expression<'a>) {
        walk::walk_expression(self, expression);
        if self.everything {
            self.values.of(self.scoping, expression);
        }
        if let Expression::CallExpression(call) = expression
            && let Expression::Identifier(callee) = &call.callee
            && callee.name == "P"
            && let [id, argument] = &call.arguments[..]
            && let Some(Expression::NumericLiteral(id)) = id.as_expression()
            && let Some(argument) = argument.as_expression()
        {
            let value = self.values.of(self.scoping, argument);
            self.answers.push((id.value as u32, value));
        }
    }
}

fn probe_answers(source: &str, everything: bool) -> Vec<(u32, Value)> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probes.mjs");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let values = Values::find(&module.program, &scoping, &imports, None, false);
    assert!(!values.opaque());
    let mut ask = AskProbes {
        values: &values,
        scoping: &scoping,
        everything,
        answers: Vec::new(),
    };
    ask.visit_program(&module.program);
    ask.answers
}

#[test]
fn probes_agree_with_node() {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/values");
    // The probes each module folds (`Known` or `OneOf`): none may stop folding.
    let expected: &[(&str, usize)] = &[
        ("r3_cap.mjs", 17),
        ("r3_ropes.mjs", 50),
        ("r3_utf16.mjs", 30),
        ("r4_pieces.mjs", 98),
    ];
    let node = std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_ok();
    if !node {
        assert!(std::env::var_os("CI").is_none(), "Node is needed in CI");
        eprintln!("skipped Node: not found");
    }
    let mut failures = Vec::new();
    for (name, folded) in expected {
        let path = directory.join(name);
        let source = std::fs::read_to_string(&path).unwrap();
        let answers = probe_answers(&source, false);
        // Asking every expression first, innermost first, answers the same.
        assert_eq!(probe_answers(&source, true), answers, "{name}");
        let candidates: Vec<(u32, Vec<String>)> = answers
            .iter()
            .filter_map(|(id, value)| {
                Some((*id, value.candidates()?.iter().map(printed).collect()))
            })
            .collect();
        assert_eq!(candidates.len(), *folded, "{name}: folded probes");
        if !node {
            continue;
        }
        // Node runs the module many times, `u()` returning a different value each time.
        let script = format!(
            r#"
const seen = {{}};
const show = (v) =>
  typeof v === "string" ? "string:" + Array.from(v, (c) => c.codePointAt(0)).join(",")
  : typeof v === "number" ? "number:" + (Object.is(v, -0) ? "-0" : String(v))
  : v === undefined ? "undefined"
  : v === null ? "null"
  : typeof v === "boolean" ? "boolean:" + v
  : typeof v;
globalThis.P = (id, v) => {{ (seen[id] ??= new Set()).add(show(v)); return v; }};
const pool = [undefined, null, 0, 1, "", "a", true, false, {{}}, [], "0"];
for (let run = 0; run < pool.length * 2; run++) {{
  globalThis.__u = pool[run % pool.length];
  await import({url:?} + "?run=" + run);
}}
for (const [id, set] of Object.entries(seen)) for (const shown of set) console.log(id + "\t" + shown);
"#,
            url = format!("file://{}", path.display())
        );
        let output = std::process::Command::new("node")
            .args(["--input-type=module", "-e", &script])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        let seen: Vec<(u32, &str)> = stdout
            .lines()
            .map(|line| {
                let (id, shown) = line.split_once('\t').unwrap();
                (id.parse().unwrap(), shown)
            })
            .collect();
        for (id, candidates) in &candidates {
            let mut observed = seen.iter().filter(|(seen, _)| seen == id).peekable();
            if observed.peek().is_none() {
                failures.push(format!("{name} P{id}: not run"));
            }
            for (_, shown) in observed {
                if !candidates.iter().any(|candidate| candidate == shown) {
                    failures.push(format!("{name} P{id}: node {shown}, facts {candidates:?}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

// ---------------------------------------------------------------------------------------------
// FACTS2 P: arrays of known items, `join`, `filter(Boolean)`, `String`, `trim`, result leaves.

#[test]
fn arrays_of_known_items_fold() {
    let answers = module(
        "const N = 'n';\nconst list = ['a', 'b'];\nconst q1 = ['a', N, null, undefined, 0].join(' ');\nconst q2 = ['a', '', false, 0, 'b'].filter(Boolean).join(' ');\nconst q3 = String(['a', 'b']) + `${[1, [, 2].length]}`;\nconst q4 = ' \\u00a0x\\t'.trim();\nconst q5 = list.join(' ');\nconst q6 = [f(), 'a'].join(' ');\nconst q7 = ['a', 'b'];\nconst q8 = [1, 2] + 1;\nconst q9 = (1).trim;\nconst q10 = String();\nfunction f() { return 'x'; }",
    );
    assert_eq!(answers.get("q1"), &string("a n   0"));
    assert_eq!(answers.get("q2"), &string("a b"));
    assert_eq!(answers.get("q3"), &string("a,b1,2"));
    assert_eq!(answers.get("q4"), &string("x"));
    // Read through a binding, an array is any object (its items may have changed).
    assert_eq!(answers.get("q5"), &Value::Dynamic(Source::Call));
    // A call whose return is not known is never "a string".
    assert_eq!(answers.get("q6"), &Value::Dynamic(Source::Call));
    assert!(matches!(answers.get("q7"), Value::Known(Const::Array(items)) if items.len() == 2));
    assert_eq!(answers.binding("q7"), Some(&Value::Dynamic(Source::Object)));
    assert_eq!(answers.get("q8"), &string("1,21"));
    assert_eq!(answers.get("q10"), &string(""));
}

/// sol3-facts-pr33 #1: in `(read() && "on") && ""` the `"on"` leaf is never the result.
#[test]
fn result_leaves_narrow_by_the_operators_around_them() {
    use solid_semantic::values::Admits;
    let source = "let read = () => 1, x = 1;\nconst OFF = false;\nexport const q1 = (read() && 'on') && '';\nexport const q2 = read() || 'dflt';\nexport const q3 = read() ?? (x ? 'a' : null);\nexport const q4 = OFF && read();\nexport const q5 = (read(), 'last');\nexport const q6 = (x ? 'a' : 0) && 'b';\nexport const q7 = `javascript:${read()}` && '/safe';\nexport const q8 = ('javascript:' + read()) || 'dflt';\nexport const q9 = `${read()}` && 'b';\nconst U = `u:${read()}`;\nexport const q10 = (U as string) ?? 'n';\nexport const q11 = `go:${read()}` ? 'a' : 'b';\nexport const q12 = (String(1) + read()) && 'b';";
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let values = Values::find(&module.program, &scoping, &imports, None, false);
    struct Leaves<'v> {
        values: &'v Values,
        scoping: &'v solid_semantic::Scoping,
        source: &'v str,
        found: Vec<(String, Vec<(String, Admits)>)>,
    }
    impl<'a> Visit<'a> for Leaves<'_> {
        fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
            if let BindingPattern::BindingIdentifier(id) = &declarator.id
                && id.name.starts_with('q')
                && let Some(init) = &declarator.init
            {
                let leaves = self
                    .values
                    .leaves(self.scoping, init)
                    .into_iter()
                    .map(|leaf| {
                        (
                            self.source[leaf.span.start as usize..leaf.span.end as usize]
                                .to_owned(),
                            leaf.admits,
                        )
                    })
                    .collect();
                self.found.push((id.name.to_string(), leaves));
            }
        }
    }
    let mut leaves = Leaves {
        values: &values,
        scoping: &scoping,
        source,
        found: Vec::new(),
    };
    leaves.visit_program(&module.program);
    let get = |name: &str| {
        leaves
            .found
            .iter()
            .find(|(asked, _)| asked == name)
            .unwrap()
            .1
            .clone()
    };
    assert_eq!(
        get("q1"),
        vec![
            ("read()".to_owned(), Admits::FALSY),
            ("''".to_owned(), Admits::ALL)
        ]
    );
    assert_eq!(
        get("q2"),
        vec![
            ("read()".to_owned(), Admits::TRUTHY),
            ("'dflt'".to_owned(), Admits::ALL)
        ]
    );
    let not_nullish = Admits::ALL.without(Admits::NULLISH);
    assert_eq!(
        get("q3"),
        vec![
            ("read()".to_owned(), not_nullish),
            ("'a'".to_owned(), Admits::ALL),
            ("null".to_owned(), Admits::ALL)
        ]
    );
    // A right operand never evaluated is no leaf.
    assert_eq!(get("q4"), vec![("OFF".to_owned(), Admits::FALSY)]);
    assert_eq!(get("q5"), vec![("'last'".to_owned(), Admits::ALL)]);
    // `'a'` is truthy: as `&&`'s left operand it is never the result.
    assert_eq!(
        get("q6"),
        vec![
            ("0".to_owned(), Admits::FALSY),
            ("'b'".to_owned(), Admits::ALL)
        ]
    );
    // A string of known non-empty start (`Values::kinds`) is never falsy, never nullish: never
    // the result as `&&`'s left operand, and `||`'s or `??`'s right operand never runs (#80).
    assert_eq!(get("q7"), vec![("'/safe'".to_owned(), Admits::ALL)]);
    assert_eq!(
        get("q8"),
        vec![("'javascript:' + read()".to_owned(), Admits::TRUTHY)]
    );
    // A template with an empty start may be `""`.
    assert_eq!(
        get("q9"),
        vec![
            ("`${read()}`".to_owned(), Admits::FALSY),
            ("'b'".to_owned(), Admits::ALL)
        ]
    );
    assert_eq!(
        get("q10"),
        vec![("U".to_owned(), Admits::ALL.without(Admits::NULLISH))]
    );
    // A test of known start: the consequent only.
    assert_eq!(get("q11"), vec![("'a'".to_owned(), Admits::ALL)]);
    // A start that rests on a built-in a program may replace (`String`) proves no kind.
    assert_eq!(
        get("q12"),
        vec![
            ("String(1) + read()".to_owned(), Admits::FALSY),
            ("'b'".to_owned(), Admits::ALL)
        ]
    );
}

#[test]
fn leaves_and_joins_are_linear() {
    let ask = |source: &String| {
        let allocator = Allocator::default();
        let document = Document::new(source, "test.tsx");
        let module = solid_syntax::parse(&allocator, &document).unwrap();
        let scoping = build_scoping(&module);
        let imports = Imports::find(&module.program);
        let values = Values::find(&module.program, &scoping, &imports, None, false);
        struct Every<'v> {
            values: &'v Values,
            scoping: &'v solid_semantic::Scoping,
            count: usize,
        }
        impl<'a> Visit<'a> for Every<'_> {
            fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
                if let Some(init) = &declarator.init {
                    self.count += self.values.leaves(self.scoping, init).len();
                    let _ = self.values.of(self.scoping, init);
                }
                walk::walk_variable_declarator(self, declarator);
            }
        }
        let mut every = Every {
            values: &values,
            scoping: &scoping,
            count: 0,
        };
        every.visit_program(&module.program);
        every.count
    };
    scaling::assert_linear(
        "Values::leaves, long && / ?? chain",
        64,
        |n| {
            // `&&` and `??` do not mix without parentheses: each step groups the chain so far.
            let mut chain = String::from("r()");
            for index in 0..n {
                let operator = if index % 2 == 0 { "&&" } else { "??" };
                chain = format!("({chain}) {operator} r()");
            }
            format!("let r = () => 1;\nexport const q = {chain};\n")
        },
        ask,
    );
    // Known starts on the left of each operator (`Values::kinds`): each left a template, a `+`
    // over the chain so far or a `const` of one, its start kept by node (#80).
    scaling::assert_linear(
        "Values::leaves, known starts beside && / || / ?:",
        64,
        |n| {
            let mut source = String::from("let r = () => 1;\nconst U0 = `u:${r()}`;\n");
            let mut chain = String::from("U0");
            for index in 0..n {
                writeln!(source, "const U{} = `u${{U{index}}}:${{r()}}`;", index + 1).unwrap();
                chain = match index % 3 {
                    0 => format!("`t:${{r()}}` && ({chain})"),
                    1 => format!("(\"p:\" + r() + U{index}) || ({chain})"),
                    _ => format!("U{index} ? ({chain}) : r()"),
                };
            }
            writeln!(source, "export const q = {chain};").unwrap();
            source
        },
        ask,
    );
    scaling::assert_linear(
        "Values::of, big arrays joined",
        32,
        |n| {
            let mut source = String::new();
            for index in 0..n {
                writeln!(
                    source,
                    "export const q{index} = [{}].filter(Boolean).join(' ');",
                    (0..60)
                        .map(|item| format!("'c{item}'"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
                .unwrap();
            }
            source
        },
        ask,
    );
}
