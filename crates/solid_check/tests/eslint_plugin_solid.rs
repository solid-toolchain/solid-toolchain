//! eslint-plugin-solid's own test suites (MIT), ported: every case of the five rules this crate
//! shares with it (`support/eslint_cases.rs`), run through the rules here.
//!
//! - **Valid** cases: the same-named rule reports nothing (and `solid/no-destructure` nothing on
//!   the `reactivity` cases, since it owns their destructuring here), but for the exceptions
//!   listed with their reason.
//! - **Invalid** cases: each is reported by the rule here that owns it, or listed as an
//!   intentional non-report with its reason. A fix is checked where one is offered.
//!
//! `no-accessor-as-prop`'s cases (`solid/no-accessor-as-prop` is a cross-module rule of
//! `solid_project`) are ported in `crates/solid_project/tests/checks.rs`.

mod support;
use support::*;

#[path = "support/eslint_cases.rs"]
mod cases;

const RULES: [&str; 5] = [
    "solid/components-return-once",
    "solid/no-destructure",
    "solid/no-react-specific-props",
    "solid/prefer-for",
    "solid/reactivity",
];

/// What every rule reports on `source`: (rule, the text covered, the number of fixes).
fn reported(source: &str) -> Vec<(&'static str, String, usize)> {
    let mut found = Vec::new();
    for rule in RULES {
        for diagnostic in check(rule, source) {
            found.push((
                rule,
                source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned(),
                diagnostic.suggestions.len(),
            ));
        }
    }
    found
}

fn reported_by(source: &str, rules: &[&str]) -> Vec<(&'static str, String, usize)> {
    reported(source)
        .into_iter()
        .filter(|(rule, ..)| rules.contains(rule))
        .collect()
}

/// Each fix applied, one at a time: it must parse and leave its rule one diagnostic fewer.
fn fixes_apply(source: &str) {
    for rule in RULES {
        let diagnostics = check(rule, source);
        for diagnostic in &diagnostics {
            for suggestion in &diagnostic.suggestions {
                let fixed = suggestion.apply(source);
                assert_eq!(
                    check(rule, &fixed).len(),
                    diagnostics.len() - 1,
                    "{rule}: {source}\n=>\n{fixed}"
                );
            }
        }
    }
}

#[test]
fn valid_cases_are_not_reported() {
    let suites: [(&str, &[&str], &[&str]); 5] = [
        (
            "reactivity",
            cases::REACTIVITY_VALID,
            &["solid/reactivity", "solid/no-destructure"],
        ),
        (
            "no-destructure",
            cases::NO_DESTRUCTURE_VALID,
            &["solid/no-destructure"],
        ),
        (
            "components-return-once",
            cases::COMPONENTS_RETURN_ONCE_VALID,
            &["solid/components-return-once"],
        ),
        ("prefer-for", cases::PREFER_FOR_VALID, &["solid/prefer-for"]),
        (
            "no-react-specific-props",
            cases::NO_REACT_SPECIFIC_PROPS_VALID,
            &["solid/no-react-specific-props"],
        ),
    ];
    // `let { a } = props` in a component's body: eslint-plugin-solid leaves it to its
    // `reactivity` (the case's own comment), where it is invalid; here `solid/no-destructure`
    // owns destructuring props, the body form included.
    let exceptions = [("no-destructure", 10)];
    for (suite, list, rules) in suites {
        for (index, source) in list.iter().enumerate() {
            if exceptions.contains(&(suite, index)) {
                assert_eq!(
                    reported_by(source, rules),
                    [("solid/no-destructure", "{ a }".to_owned(), 0)]
                );
                continue;
            }
            assert_eq!(
                reported_by(source, rules),
                [],
                "{suite} valid[{index}]: {source}"
            );
        }
    }
}

#[test]
fn no_destructure_invalid() {
    // None is fixed (#192, #195): the parameter fix needs every render site seen in the module,
    // passing each moved key a value the same at every read, and no case renders its component
    // here (an export's parents are unseen). Without that, the plain properties, the string key
    // (`'a'`), the local named `props`, the HOC's argument and the typed parameter (7, 9-12, 35,
    // 36) that eslint-plugin-solid rewrites stay reported, unfixed.
    for (index, source) in cases::NO_DESTRUCTURE_INVALID.iter().enumerate() {
        let found = reported_by(source, &["solid/no-destructure"]);
        if index == 8 {
            // Intentionally not reported: `({})` binds nothing, so nothing is read once.
            assert_eq!(found, [], "invalid[{index}]: {source}");
            continue;
        }
        if index == 2 {
            // Not reported: `Inner` is rendered only by this module's one tag, which passes
            // the constant `label="hi"` (the per-prop constancy fact, facts-gaps L7), so the
            // local holds what `props.label` reads at every read.
            assert_eq!(found, [], "invalid[{index}]: {source}");
            continue;
        }
        assert_eq!(found.len(), 1, "invalid[{index}]: {source}");
        // Not fixed, as eslint-plugin-solid does not either: a nested pattern (0, 1), `props`
        // already meaning something (2, 3, 4), a default reading another prop (5, 6). Not
        // fixed, where eslint-plugin-solid rewrites: a computed key that is not a string
        // literal (13, 14: `props['a' + '']` evaluates the key at every read); a default
        // (15-22, 38, 41: `merge({ a: 5 }, props)` takes an explicit `a={undefined}`, the
        // default does not); a rest (23-34, 37, 39, 40: `splitProps`/`omit` and the import
        // depend on the Solid version).
        assert_eq!(found[0].2, 0, "invalid[{index}]: {source}");
        fixes_apply(source);
    }
}

#[test]
fn components_return_once_invalid() {
    for (index, source) in cases::COMPONENTS_RETURN_ONCE_INVALID.iter().enumerate() {
        // As a module: a possible classic script proves no props premise.
        let source = &format!("export {{}};\n{source}");
        let found = reported_by(source, &["solid/components-return-once"]);
        if matches!(index, 0..=5 | 9) {
            // Intentionally not reported (audit 3, item 8): an undeclared `condition` and
            // `Math.random()` are unknown conditions, which may never change; the rule reports
            // only one proven able to change.
            assert_eq!(found, [], "invalid[{index}]: {source}");
            continue;
        }
        // 6-8 (`function Component(props)`) are in an ES module that neither renders, exports
        // nor calls `Component`: it never runs (#260, ruling M), not reported. Exported, each
        // is reported and fixed as before.
        let exported;
        let source = if matches!(index, 6..=8) {
            assert_eq!(found, [], "invalid[{index}]: {source}");
            exported = source.replace("\nfunction Component", "\nexport function Component");
            &exported
        } else {
            source
        };
        let found = reported_by(source, &["solid/components-return-once"]);
        assert_eq!(found.len(), 1, "invalid[{index}]: {source}");
        // A guard (`if (c) return a;` right before the final return) and a conditional return
        // get `<Show>`/`<Switch>` (when they are the built-ins) and a fragment; `a || b` a
        // fragment only.
        let fixes = match index {
            8 => 1,
            _ => 2,
        };
        assert_eq!(found[0].2, fixes, "invalid[{index}]: {source}");
        fixes_apply(source);
    }
}

#[test]
fn prefer_for_invalid() {
    use solid_check::types::Answer;
    for (index, source) in cases::PREFER_FOR_INVALID.iter().enumerate() {
        // Every case maps `props.data`, which the facts do not prove an array: without a type
        // layer, not reported (a `<For>` over a custom collection's own `.map` renders
        // nothing: facts-gaps L2).
        assert_eq!(
            reported_by(source, &["solid/prefer-for"]),
            [],
            "invalid[{index}]: {source}"
        );
        // Where the type layer proves it an array, reported as eslint-plugin-solid does.
        let typed = |source: &str| check_typed("solid/prefer-for", source, |_, _| Answer::Yes).0;
        let found = typed(source);
        assert_eq!(found.len(), 1, "invalid[{index}]: {source}");
        // No fix on a type-only proof (#171): a declared array may be sparse, or no array.
        assert!(
            found[0].suggestions.is_empty(),
            "invalid[{index}]: {source}"
        );
        // Over a dense array made in place: a rest parameter (6) cannot be `<For>`'s child; an
        // index (7) is read as its accessor. A row that inserts `d.text` (0 to 4), not proven a
        // primitive, keeps no fix (#232 (b): a function there is called on every run of
        // `.map`, once under `<For>`).
        // Under a host attesting no hydration: `props.data` is not proven the same in both
        // builds (#232 (c)).
        let dense = source.replace("props.data", "[...props.data]");
        let typed = |source: &str| {
            check_typed_under(
                "solid/prefer-for",
                source,
                solid_kernel::SourceType::tsx(),
                spa_render(),
                |_, _| Answer::Yes,
            )
            .0
        };
        let found = typed(&dense);
        assert_eq!(found.len(), 1, "invalid[{index}]: {dense}");
        assert_eq!(
            found[0].suggestions.len(),
            usize::from(index == 5 || index == 7),
            "invalid[{index}]: {dense}"
        );
        for suggestion in &found[0].suggestions {
            let fixed = suggestion.apply(&dense);
            assert_eq!(typed(&fixed), [], "{dense}\n=>\n{fixed}");
        }
    }
}

#[test]
fn no_react_specific_props_invalid() {
    // eslint-plugin-solid's cases are untyped JavaScript: a file TypeScript does not check
    // (`// @ts-nocheck` here, since `check` parses TSX). In a checked file TypeScript reports
    // TS2322 on each, and the rule leaves them to it (facts-gaps L4).
    for (index, source) in cases::NO_REACT_SPECIFIC_PROPS_INVALID.iter().enumerate() {
        let source = &format!("// @ts-nocheck\n{source}");
        let found = reported_by(source, &["solid/no-react-specific-props"]);
        // `className`/`htmlFor` on a component (4, 8): its props are its own, and Solid passes
        // them on as written; only a native element writes them as HTML attributes.
        let expected = usize::from(![4, 8].contains(&index));
        assert_eq!(found.len(), expected, "invalid[{index}]: {source}");
        fixes_apply(source);
    }
}

#[test]
fn reactivity_invalid() {
    // 4 (`const { value: valueProp } = props`, `solid/no-destructure`'s), 5 (a prop read once,
    // then read in a memo's function) and 48 (a `merge` result's member read once and shown in
    // JSX) are in ES modules that neither render nor export `Component`: it never runs (#262,
    // #259), not reported. `reactivity_invalid_where_the_component_runs` exports them: reported.
    let reported_here: [(usize, &str, &str); 1] = [
        // `const { item } = props` and `{item}`.
        (70, "solid/no-destructure", "{ item }"),
    ];
    for (index, source) in cases::REACTIVITY_INVALID.iter().enumerate() {
        let found: Vec<(&str, String)> =
            reported_by(source, &["solid/reactivity", "solid/no-destructure"])
                .into_iter()
                .map(|(rule, text, _)| (rule, text))
                .collect();
        match reported_here.iter().find(|(at, ..)| *at == index) {
            Some((_, rule, text)) => {
                assert_eq!(
                    found,
                    [(*rule, (*text).to_owned())],
                    "invalid[{index}]: {source}"
                );
            }
            // Intentionally not reported (the reasons, by eslint-plugin-solid's message):
            //
            // - untracked reads outside JSX (0, 1, 6, 8, 26, 44-47, 49-52): a read in setup code,
            //   `console.log`, an initial value (`createSignal(props.value)`) or a custom hook's
            //   argument. Whether it is stale depends on when the code runs and whether the
            //   value changes, which the compiler's facts do not say.
            // - a capture read through (2: `value()`): the captured value may be an accessor or
            //   a store, reactive however reached, as `node.kind` is.
            // - derived functions (7, 9-13: `derived()`), which would need the reactivity of
            //   every function.
            // - a custom module source (3: `createSignal` from "my-solid-renderer", a setting
            //   this rule does not have; with Solid's import and its setter used it is
            //   reported, see `computed_once_from_a_signal` below: without a setter nothing can
            //   write the signal, so `doubled` shows the only value there is).
            // - unused primitives (14-17): style, not reactivity lost.
            // - an uncalled signal (18-24, 38, 39): as a JSX child (18, 19) the compiler calls
            //   a function child, so nothing is lost; as a native attribute (20) it is
            //   `solid/no-accessor-as-prop`'s (`solid_project`); in arithmetic, template literals
            //   and members (21-24, 38, 39), outside both rules' positions.
            // - a native element's handler passed as is (25): Solid binds handlers once by
            //   design (ruled upstream); not a stale read.
            // - a provider's `value` (27-30), `runWithOwner` (31, 32), conditional derived
            //   functions (33), `dynamic` from another library (34, 35), async tracked scopes and
            //   reads after `await` (36, 37, 53-59, 69), `mapArray`/`indexArray` (40-42), a
            //   `static*` prop outside a component (43): runtime semantics of Solid's API, not
            //   the compiler's tracked positions.
            // - captures read in returned functions (60, 61, 63, 67, 68): when they run is the
            //   caller's, which the facts do not show.
            // - captures read in event handlers (62, 64-66) of a signal nothing writes: its
            //   setter is never used (62) or not bound (64-66), so the value read once is the
            //   only one it will have (`Calls::changes`). With a setter used, they are reported
            //   (`tests/reactivity.rs`, `stale_captures`).
            None => assert_eq!(found, [], "invalid[{index}]: {source}"),
        }
        fixes_apply(source);
    }
}

/// `reactivity_invalid`'s 5 and 48 with `Component` exported (another module may render it):
/// reported, as eslint-plugin-solid does.
#[test]
fn reactivity_invalid_where_the_component_runs() {
    for (index, text) in [(5, "valueProp"), (48, "value")] {
        let source =
            cases::REACTIVITY_INVALID[index].replace("const Component", "export const Component");
        assert_ne!(source, cases::REACTIVITY_INVALID[index]);
        let found: Vec<(&str, String)> = reported_by(&source, &["solid/reactivity"])
            .into_iter()
            .map(|(rule, text, _)| (rule, text))
            .collect();
        assert_eq!(found, [("solid/reactivity", text.to_owned())], "{source}");
    }
}

#[test]
fn computed_once_from_a_signal() {
    // eslint-plugin-solid's invalid[3], with Solid's own import and the setter used, exported (a
    // component nothing renders, exports or calls never runs: #259).
    let source = "import { createSignal } from \"solid-js\";\nexport const Component = () => {\n  const [count, setCount] = createSignal(0);\n  const doubled = count() * 2;\n  return <div onClick={() => setCount(1)}>{doubled}</div>;\n};";
    let found = check("solid/reactivity", source);
    assert_eq!(spans(source, &found), ["doubled"]);
    assert!(
        found[0]
            .message
            .contains("`doubled` holds `count() * 2`, computed from the signal's value"),
        "{}",
        found[0].message
    );
    // A computed value is never inlined: its operators' conversions would run again.
    assert!(found[0].suggestions.is_empty());
}
