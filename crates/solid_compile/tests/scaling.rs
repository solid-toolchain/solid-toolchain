//! Cost of a compile in the module's size (FACTS2 §5, debts 2, 3, 6, 7): each shape at n, 2n and
//! 4n. Linear, 4n costs about four times n; quadratic, sixteen.

use std::time::{Duration, Instant};

use solid_compile::{DomOptions, Generate, Passes, SsrOptions, TransformOptions, transform};

#[derive(Clone, Copy)]
enum Target {
    Dom,
    Ssr,
}

fn options(target: Target, lower_show: bool) -> TransformOptions<'static> {
    TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("input.tsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins: &[],
        lower_show,
        generate: match target {
            Target::Dom => dom(),
            Target::Ssr => Generate::Ssr(SsrOptions {
                module_name: "@solidjs/web",
                hydratable: false,
                validate: true,
                wrap_conditionals: true,
                memo_wrapper: Some("memo"),
                component_names: false,
                location_base: None,
                hoist_props: false,
                dev: false,
            }),
        },
        passes: Passes::default(),
    }
}

fn dom() -> Generate<'static> {
    Generate::Dom(DomOptions {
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
    })
}

/// n, 2n and 4n, interleaved over three rounds (so a burst of load on the machine hits every
/// size alike), the fastest run of each: 4n stays under 9× n (16× when quadratic), with a small
/// absolute slack for timer noise on fast inputs.
fn assert_linear(
    shape: &str,
    n: usize,
    target: Target,
    lower_show: bool,
    input: impl Fn(usize) -> String,
) {
    if std::env::var("SCALING_ONLY").is_ok_and(|only| !shape.contains(&only)) {
        return;
    }
    let n = std::env::var("SCALING_N").map_or(n, |n| n.parse().unwrap());
    let sources: Vec<String> = [n, n * 2, n * 4].map(&input).into();
    let options = options(target, lower_show);
    let mut best = [Duration::MAX; 3];
    let rounds = std::env::var("SCALING_ROUNDS").map_or(3, |r| r.parse().unwrap());
    for _ in 0..rounds {
        for (source, best) in sources.iter().zip(&mut best) {
            let started = Instant::now();
            let output = transform(source, &options).unwrap();
            *best = (*best).min(started.elapsed());
            assert!(!output.code.is_empty());
        }
    }
    let [first, second, large] = best;
    if std::env::var_os("SCALING_PRINT").is_some() {
        eprintln!(
            "{shape}: {n}: {first:?}, {}: {second:?}, {}: {large:?}",
            n * 2,
            n * 4
        );
        return;
    }
    assert!(
        large < first * 9 + Duration::from_millis(30),
        "{shape}: {n}: {first:?}, {}: {second:?}, {}: {large:?}",
        n * 2,
        n * 4
    );
}

fn repeat(count: usize, item: impl Fn(usize) -> String) -> String {
    (0..count).map(item).collect()
}

/// Debt 2: sibling elements under one parent.
#[test]
fn sibling_elements_are_linear() {
    assert_linear("static siblings", 8_000, Target::Dom, false, |count| {
        format!(
            "const v = <section>{}</section>;\n",
            repeat(count, |index| format!("<p title=\"t{index}\">x</p>"))
        )
    });
    assert_linear(
        "siblings with a dynamic attribute",
        8_000,
        Target::Dom,
        false,
        |count| {
            format!(
                "const v = <section>{}</section>;\n",
                repeat(count, |index| format!("<p title={{t{index}()}}>x</p>"))
            )
        },
    );
    assert_linear(
        "siblings, the last one dynamic",
        8_000,
        Target::Dom,
        false,
        |count| {
            format!(
                "const v = <section>{}<p title={{t()}}>x</p></section>;\n",
                repeat(count, |_| "<p>x</p>".to_owned())
            )
        },
    );
    assert_linear(
        "siblings with a dynamic child",
        8_000,
        Target::Dom,
        false,
        |count| {
            format!(
                "const v = <section>{}</section>;\n",
                repeat(count, |index| format!("<p>{{t{index}()}}</p>"))
            )
        },
    );
    assert_linear("component siblings", 8_000, Target::Dom, false, |count| {
        format!(
            "const v = <section>a{}b</section>;\n",
            repeat(count, |_| "<C />".to_owned())
        )
    });
    assert_linear(
        "holes between elements",
        8_000,
        Target::Dom,
        false,
        |count| {
            format!(
                "const v = <section>{}</section>;\n",
                repeat(count, |index| format!("<p />{{t{index}()}}"))
            )
        },
    );
    assert_linear(
        "text and expression siblings",
        8_000,
        Target::Dom,
        false,
        |count| {
            format!(
                "const v = <section>{}</section>;\n",
                repeat(count, |index| format!("a{{t{index}()}}"))
            )
        },
    );
}

/// Deep shapes run on a large stack: their depth is the recursive parser's and planner's limit
/// (FACTS2 §5 debt 8), not what this measures.
fn deep(test: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(test)
        .unwrap()
        .join()
        .unwrap();
}

/// Nested elements, each with a text sibling before it (the subtree question per level).
#[test]
fn nested_elements_are_linear() {
    deep(|| {
        assert_linear("nested elements", 1_000, Target::Dom, false, |count| {
            format!(
                "const v = {}<b>{{t()}}</b>{};\n",
                "<div>x".repeat(count),
                "</div>".repeat(count)
            )
        });
        assert_linear(
            "nested static elements",
            1_000,
            Target::Dom,
            false,
            |count| {
                format!(
                    "const v = <main>{{t()}}{}{}</main>;\n",
                    "<div>x".repeat(count),
                    "</div>".repeat(count)
                )
            },
        );
        assert_linear(
            "nested dynamic elements",
            1_000,
            Target::Dom,
            false,
            |count| {
                format!(
                    "const v = {}{};\n",
                    "<div title={t()}>x".repeat(count),
                    "</div>".repeat(count)
                )
            },
        );
    });
}

/// Debt 6: distinct attributes on one element.
#[test]
fn attributes_of_one_element_are_linear() {
    assert_linear("static attributes", 8_000, Target::Dom, false, |count| {
        format!(
            "const v = <div {} />;\n",
            repeat(count, |index| format!("a{index}=\"{index}\" "))
        )
    });
    assert_linear("dynamic attributes", 8_000, Target::Dom, false, |count| {
        format!(
            "const v = <div {} />;\n",
            repeat(count, |index| format!("a{index}={{t{index}()}} "))
        )
    });
}

/// Debt 7: many one-element components.
#[test]
fn one_element_components_are_linear() {
    assert_linear(
        "one-element components",
        8_000,
        Target::Dom,
        false,
        |count| {
            repeat(count, |index| {
                format!("function C{index}() {{ return <div />; }}\n")
            })
        },
    );
    assert_linear(
        "exported one-element components",
        8_000,
        Target::Dom,
        false,
        |count| {
            repeat(count, |index| {
                format!("export function C{index}() {{ return <div title={{t()}} />; }}\n")
            })
        },
    );
    assert_linear(
        "one-element components, SSR",
        8_000,
        Target::Ssr,
        false,
        |count| {
            repeat(count, |index| {
                format!("export function C{index}() {{ return <div title={{t()}} />; }}\n")
            })
        },
    );
}
