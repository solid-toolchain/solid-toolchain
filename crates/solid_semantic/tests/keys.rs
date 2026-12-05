//! Object literal keys (`values::keys`) and JSX attribute values (`Values::of_attribute`):
//! the names against Node (`for…in` of the object, the keys Solid's `style()` and `ssrStyle`
//! iterate), the kinds, the incomplete objects, and the cost.

use std::fmt::Write as _;

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, JSXAttribute, ObjectExpression, VariableDeclarator};
use oxc_ast_visit::{Visit, walk};
use solid_kernel::Document;
use solid_semantic::values::{Incomplete, KeyKind, KeyName, Keys, Unkeyed, Value, Values};
use solid_semantic::{Const, Imports, build_scoping};

/// The keys of each `const qN = { … }` initializer, in order, and each JSX attribute's value.
fn answers(source: &str) -> (Vec<Keys>, Vec<(String, Value)>) {
    struct Objects<'s, 'a> {
        values: &'s Values,
        scoping: &'s solid_semantic::Scoping,
        keys: Vec<Keys>,
        attributes: Vec<(String, Value)>,
        _marker: std::marker::PhantomData<&'a ()>,
    }
    impl<'a> Visit<'a> for Objects<'_, 'a> {
        fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
            if let Some(Expression::ObjectExpression(object)) = &declarator.init {
                let object: &ObjectExpression<'a> = object;
                self.keys.push(solid_semantic::values::keys(object, |key| {
                    self.values.of(self.scoping, key)
                }));
            }
            walk::walk_variable_declarator(self, declarator);
        }
        fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
            if let Some(value) = &attribute.value {
                self.attributes.push((
                    attribute.name.get_identifier().name.to_string(),
                    self.values.of_attribute(self.scoping, value),
                ));
            }
            walk::walk_jsx_attribute(self, attribute);
        }
    }
    let allocator = Allocator::default();
    let document = Document::new(source, "keys.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let values = Values::find(&module.program, &scoping, &imports, None, false);
    let mut objects = Objects {
        values: &values,
        scoping: &scoping,
        keys: Vec::new(),
        attributes: Vec::new(),
        _marker: std::marker::PhantomData,
    };
    objects.visit_program(&module.program);
    (objects.keys, objects.attributes)
}

fn names(keys: &Keys) -> Vec<Option<&str>> {
    keys.list
        .iter()
        .map(|key| match &key.name {
            KeyName::Known(name) => Some(name.as_str()),
            KeyName::Unknown(_) => None,
        })
        .collect()
}

/// Objects whose keys the facts know whole, against Node's `for…in` (what Solid 2.0.4's
/// `style()` iterates on the client) as a set.
const OBJECTS: &[&str] = &[
    "{ fontSize: 1, \"font-size\": 2, 'x-y': 3 }",
    "{ 1e3: 1, 0x10: 2, 1.50: 3, .5: 4, 0: 5, 1_000_000: 6, 1e21: 7 }",
    "{ [K]: 1, [K + \"Size\"]: 2, [N]: 3, [`a${K}`]: 4, [[1, 2]]: 5, [null]: 6, [true]: 7 }",
    "{ fontSize, a() {}, get b() { return 1; }, set c(v) {} }",
    "{ [\"__proto__\"]: 1, a: 2 }",
    "{ __proto__ }",
    "{ a: 1, a: 2, A: 3 }",
    "{ \"\": 1, \" \": 2 }",
];

#[test]
fn names_agree_with_node() {
    let mut source = String::from(
        "export {};\nconst K = \"font\";\nconst N = 2;\nconst __proto__ = 1;\nconst fontSize = 1;\n",
    );
    for (index, object) in OBJECTS.iter().enumerate() {
        writeln!(source, "const q{index} = {object};").unwrap();
    }
    let (keys, _) = answers(&source);
    assert_eq!(keys.len(), OBJECTS.len());
    let facts: Vec<Vec<String>> = keys
        .iter()
        .map(|keys| {
            assert_eq!(keys.incomplete, None, "{keys:?}");
            let mut names: Vec<String> = names(keys)
                .into_iter()
                .map(|name| name.expect("known").to_owned())
                .collect();
            names.sort();
            names.dedup();
            names
        })
        .collect();
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        assert!(std::env::var_os("CI").is_none(), "Node is needed in CI");
        eprintln!("skipped: no node");
        return;
    }
    let mut script = source.clone();
    script.push_str("const out = [];\n");
    for index in 0..OBJECTS.len() {
        writeln!(
            script,
            "{{ const k = []; for (const key in q{index}) k.push(Array.from(key, (c) => c.codePointAt(0)).join(\",\")); out.push(k.join(\"|\")); }}"
        )
        .unwrap();
    }
    script.push_str("console.log(out.join('\\n'));\n");
    let directory = std::env::temp_dir().join(format!("solid-keys-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("keys.mjs");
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
    let node: Vec<Vec<String>> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| {
            // Each key as its code points (`""` is a key too: an empty field).
            let mut names: Vec<String> = line
                .split('|')
                .map(|key| {
                    key.split(',')
                        .filter(|code| !code.is_empty())
                        .map(|code| char::from_u32(code.parse().unwrap()).unwrap())
                        .collect()
                })
                .collect();
            names.sort();
            names
        })
        .collect();
    assert_eq!(facts, node);
}

#[test]
fn kinds_spans_and_what_is_not_known() {
    let source = "export {};\nlet k = String(Math.random());\nconst S = Symbol();\n\
        const q0 = { a: 1, b, c() {}, get d() { return 1; }, set e(v) {}, [k]: 1, [S]: 2, 1n: 3 };\n\
        const q1 = { a: 1, ...rest, b: 2 };\n\
        const q2 = { __proto__: base, a: 1 };\n\
        const q3 = { \"__proto__\": base, a: 1 };\n";
    let (keys, _) = answers(source);
    let kinds: Vec<KeyKind> = keys[0].list.iter().map(|key| key.kind).collect();
    assert_eq!(
        kinds,
        [
            KeyKind::Value,
            KeyKind::Shorthand,
            KeyKind::Method,
            KeyKind::Getter,
            KeyKind::Setter,
            KeyKind::Value,
            KeyKind::Value,
            KeyKind::Value
        ]
    );
    assert_eq!(
        names(&keys[0]),
        [
            Some("a"),
            Some("b"),
            Some("c"),
            Some("d"),
            Some("e"),
            None,
            None,
            None
        ]
    );
    // Each unknown name says why.
    let reasons: Vec<Option<Unkeyed>> = keys[0]
        .list
        .iter()
        .map(|key| match key.name {
            KeyName::Unknown(why) => Some(why),
            KeyName::Known(_) => None,
        })
        .collect();
    assert_eq!(
        reasons[5..],
        [
            Some(Unkeyed::Computed),
            Some(Unkeyed::Computed),
            Some(Unkeyed::BigInt)
        ]
    );
    assert!(keys[0].list[5].computed);
    assert_eq!(
        &source[keys[0].list[5].span.start as usize..keys[0].list[5].span.end as usize],
        "k"
    );
    assert_eq!(keys[0].incomplete, None);
    // A spread copies keys the facts do not list.
    assert_eq!(names(&keys[1]), [Some("a"), Some("b")]);
    assert_eq!(keys[1].incomplete, Some(Incomplete::Spread));
    // `__proto__: value` sets the prototype, in either spelling of a static key.
    assert_eq!(names(&keys[2]), [Some("a")]);
    assert_eq!(keys[2].incomplete, Some(Incomplete::Proto));
    assert_eq!(names(&keys[3]), [Some("a")]);
    assert_eq!(keys[3].incomplete, Some(Incomplete::Proto));
    // The list is the definitions in source order, duplicates kept: not `Object.keys`' order
    // (`1, 2, z` here), nor one entry per key.
    let (keys, _) = answers("export {};\nconst q0 = { z: 0, 2: 0, 1: 0, z: 1 };\n");
    assert_eq!(
        names(&keys[0]),
        [Some("z"), Some("2"), Some("1"), Some("z")]
    );
    // A value written as a literal: where its text is, as the source spells it.
    let source = "export {};\nconst v = 1;\n\
        const q0 = { a: \"x y\", b: 'q', c: 1.5e3, d: `t u`, e: (\"p\"), f: \"\\u003b\", g: v, h: -1, i: `${v}`, j, k() {}, get l() { return 1; } };\n";
    let (keys, _) = answers(source);
    let literals: Vec<Option<&str>> = keys[0]
        .list
        .iter()
        .map(|key| {
            key.literal
                .map(|span| &source[span.start as usize..span.end as usize])
        })
        .collect();
    assert_eq!(
        literals,
        [
            Some("x y"),
            Some("q"),
            Some("1.5e3"),
            Some("t u"),
            Some("p"),
            // An escape is still an escape in the source's text.
            Some("\\u003b"),
            None,
            None,
            None,
            None,
            None,
            None
        ]
    );
    // An opaque module (a classic script: no `import`, no `export`) knows no computed key.
    let (keys, _) = answers("const K = \"a\";\nconst q0 = { [K]: 1, b: 2 };\n");
    assert_eq!(names(&keys[0]), [None, Some("b")]);
}

#[test]
fn attribute_values() {
    let source = "export {};\nconst C = \"c\";\nconst v = <div a=\"x &amp; y &#x41;&nope;\" b={\"p\" + C} c={`t`} d={<i />} f=\"&#55357;&#56832;\" />;\n";
    let (_, attributes) = answers(source);
    let string = |text: &str| Value::Known(Const::String(text.into()));
    assert_eq!(
        attributes,
        [
            ("a".to_owned(), string("x & y A&nope;")),
            ("b".to_owned(), string("pc")),
            ("c".to_owned(), string("t")),
            ("d".to_owned(), Value::Dynamic(solid_semantic::Source::Jsx)),
            ("f".to_owned(), string("😀")),
        ]
    );
}

/// One pass over the properties, one question per computed key (kept by node): n keys, half
/// computed, cost linear work (`solid_kernel::work`), never timed.
#[test]
fn many_keys_stay_linear() {
    scaling::assert_linear(
        "Values::keys, many keys of one object",
        5_000,
        |n| {
            let mut source = String::from("export {};\nconst K = \"k\";\nconst q0 = {");
            for index in 0..n {
                if index % 2 == 0 {
                    write!(source, " a{index}: 1,").unwrap();
                } else {
                    write!(source, " [K + {index}]: 1,").unwrap();
                }
            }
            source.push_str(" };\n");
            (source, n)
        },
        |(source, n)| {
            let (keys, _) = answers(source);
            assert_eq!(keys[0].list.len(), *n);
            assert!(
                keys[0]
                    .list
                    .iter()
                    .all(|key| matches!(key.name, KeyName::Known(_)))
            );
        },
    );
}
