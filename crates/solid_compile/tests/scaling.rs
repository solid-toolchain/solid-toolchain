//! Cost of a compile in the module's size (FACTS2 §5, debts 2, 3, 6, 7): each shape at n, 2n and
//! 4n. Linear, 4n costs about four times n; quadratic, sixteen.

use std::time::{Duration, Instant};

use solid_compile::{
    Bundler, DomOptions, Generate, Passes, RefreshOptions, SsrOptions, TransformOptions, transform,
    transform_refresh,
};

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
/// absolute slack for timer noise on fast inputs. `SCALING_PRINT` prints the times instead,
/// `SCALING_ONLY` keeps the shapes whose name holds it, `SCALING_N` and `SCALING_ROUNDS` change
/// n and the rounds.
fn assert_linear(
    shape: &str,
    n: usize,
    target: Target,
    lower_show: bool,
    input: impl Fn(usize) -> String,
) {
    let options = options(target, lower_show);
    linear(shape, n, input, |source| {
        let started = Instant::now();
        let output = transform(source, &options).unwrap();
        let elapsed = started.elapsed();
        assert!(!output.code.is_empty());
        elapsed
    });
}

/// [`assert_linear`] on the compile less its one scoping build: oxc's `SemanticBuilder` carries
/// each unresolved reference up one scope at each scope exit, so a module whose every level
/// names an outer binding (`<Show>` itself) costs it Θ(depth × references) (FACTS2 §5 debt 4,
/// oxc 0.144 and 0.160 alike), which is not what this measures.
fn assert_linear_less_scoping(
    shape: &str,
    n: usize,
    target: Target,
    lower_show: bool,
    input: impl Fn(usize) -> String,
) {
    let options = options(target, lower_show);
    linear(shape, n, input, |source| {
        let started = Instant::now();
        let output = transform(source, &options).unwrap();
        let elapsed = started.elapsed();
        assert!(!output.code.is_empty());
        let allocator = oxc_allocator::Allocator::default();
        let module =
            solid_syntax::parse_source(&allocator, source, solid_kernel::SourceType::jsx())
                .unwrap();
        let started = Instant::now();
        std::hint::black_box(solid_semantic::build_scoping(&module));
        elapsed.saturating_sub(started.elapsed())
    });
}

fn linear(
    shape: &str,
    n: usize,
    input: impl Fn(usize) -> String,
    measure: impl Fn(&str) -> Duration,
) {
    if std::env::var("SCALING_ONLY").is_ok_and(|only| !shape.contains(&only)) {
        return;
    }
    // One measurement at a time: the tests run in parallel, and one shape's runs would load the
    // machine under another's.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _measuring = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let n = std::env::var("SCALING_N").map_or(n, |n| n.parse().unwrap());
    let sources: Vec<String> = [n, n * 2, n * 4].map(&input).into();
    let mut best = [Duration::MAX; 3];
    let rounds = std::env::var("SCALING_ROUNDS").map_or(3, |r| r.parse().unwrap());
    for _ in 0..rounds {
        for (source, best) in sources.iter().zip(&mut best) {
            *best = (*best).min(measure(source));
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

/// Debt 3: `<Show>` callbacks nested in each other, each lowered, each reading its own
/// parameter, with `when` an accessor (the shape that walked every nested callback once per
/// callback around it) and a literal. Less the scoping build (see
/// [`assert_linear_less_scoping`]). Release builds only (`cargo test --release -p
/// solid_compile --test scaling`): a debug build also rebuilds the scoping of a copy of the tree
/// at the end of each generation that changed nothing (`solid_semantic::current::check`), each
/// rebuild Θ(depth × references) as well.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "debug builds rebuild the scoping per generation"
)]
fn nested_show_callbacks_are_linear() {
    let show = |when: &'static str| {
        move |count: usize| {
            let mut body = String::from("<b />");
            for index in (0..count).rev() {
                body = format!(
                    "<Show when={{{when}}}>{{(v{index}) => <b>{{v{index}().x}}{body}</b>}}</Show>"
                );
            }
            format!(
                "import {{ Show, createSignal }} from \"solid-js\";\nconst [s] = createSignal(0);\nexport const A = () => <div>{body}</div>;\n"
            )
        }
    };
    deep(move || {
        for (shape, target, when) in [
            ("nested Show callbacks, an accessor", Target::Dom, "s()"),
            ("nested Show callbacks, a literal", Target::Dom, "true"),
            ("nested Show callbacks, SSR", Target::Ssr, "s()"),
        ] {
            assert_linear_less_scoping(shape, 400, target, true, show(when));
        }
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
    assert_linear(
        "attributes with one value",
        16_000,
        Target::Dom,
        false,
        |count| {
            format!(
                "export const A = () => <div {}/>;\n",
                repeat(count, |index| format!("a{index}=\"v\" "))
            )
        },
    );
    assert_linear(
        "attributes with one value, SSR",
        16_000,
        Target::Ssr,
        false,
        |count| {
            format!(
                "export const A = () => <div {}/>;\n",
                repeat(count, |index| format!("a{index}=\"v\" "))
            )
        },
    );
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

/// Debt 7: the refresh registrations of n top-level components. Which functions declaration
/// merging leaves alone was a scan of every top-level binding per function, and whether a
/// declarator carries `@refresh component` a scan of every comment per declarator.
#[test]
fn refresh_registrations_are_linear() {
    let refresh = RefreshOptions {
        filename: Some("input.jsx"),
        bundler: Bundler::Vite,
        fix_render: true,
        granular: true,
        import_source: None,
        source_map: false,
    };
    type Item = fn(usize) -> String;
    let shapes: [(&str, Item); 3] = [
        ("refresh: functions", |index| {
            format!("function C{index}() {{ return <div />; }}\n")
        }),
        ("refresh: exported functions", |index| {
            format!("export function C{index}() {{ return <div />; }}\n")
        }),
        ("refresh: commented call-shaped components", |index| {
            format!(
                "// note {index}\nexport const C{index} = styled(\"div\");\nconst u{index} = <C{index} />;\n"
            )
        }),
    ];
    for (shape, item) in shapes {
        linear(
            shape,
            8_000,
            |count| {
                let mut source = String::from("import { styled } from \"x\";\n");
                source.push_str(&repeat(count, item));
                source
            },
            |source| {
                let started = Instant::now();
                let output = transform_refresh(source, &refresh).unwrap();
                let elapsed = started.elapsed();
                assert!(!output.code.is_empty());
                elapsed
            },
        );
    }
}
