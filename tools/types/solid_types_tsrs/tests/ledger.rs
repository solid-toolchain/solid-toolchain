//! FACTS2 T2's validation: `Ask::Rejected` against `typescript@7.0.2` on the value forms of
//! sol-facts-pr28's case ledger (`keyed` on Solid 2.0.4's `For` and `Show`: literals,
//! assertions, `satisfies`, unary and logical operators, templates, an unbound name,
//! `@ts-expect-error` and `@ts-ignore`), with the real `solid-js@2.0.4` and `@solidjs/web@2.0.4`
//! types (the repository's `node_modules`: `pnpm install` first).
//!
//! Each row's `tsc` column is the codes of [`CODES`] that `tsc -p . --pretty false` (7.0.2,
//! `strict`, `jsx: preserve`, `jsxImportSource: @solidjs/web`, `moduleResolution: bundler`)
//! reported starting inside the row's `keyed` attribute (its name to its value's closing brace),
//! recorded once from the fixtures this file writes. The test asserts, per row, that tsrs's
//! answer is yes exactly where `tsc` reported one, and what the two forms report: the non-gate
//! form (`report_unless_rejected`) everywhere but yes, the gate form (`report_where_accepted`)
//! only on no.

use std::path::{Path, PathBuf};

use solid_check::{Check, CheckCx, Needs, RuleSetting};
use solid_kernel::{Severity, Span};
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};

/// The codes TypeScript reports on a value form there (sol-facts-pr28's ledger): no overload
/// (TS2769), always truthy/falsy or nullish (TS2869, TS2871, TS2872, TS2873), `satisfies`
/// (TS1360), an unbound name (TS2304), and a plain assignment (TS2322).
const CODES: [u32; 8] = [1360, 2304, 2322, 2769, 2869, 2871, 2872, 2873];

struct Row {
    name: &'static str,
    text: &'static str,
    /// The [`CODES`] `tsc` 7.0.2 reported starting in the attribute.
    tsc: &'static [u32],
}

const ROWS: &[Row] = &[
    Row {
        name: "for_bare",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "for_explicit",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={true} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "for_false",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={false} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_negation",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={!false} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "for_assertion_const",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={true as const} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "for_satisfies",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={true satisfies boolean} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "for_explicit_assertion_boolean",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={true as boolean} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_explicit_assertion_unknown",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={true as unknown} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_explicit_assertion_number",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={true as unknown as number} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_assertion_nonnever",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={(true as boolean)!} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_logical_true",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={false || true} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "for_logical_widened",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={false || (true as boolean)} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_comparison",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={1 === 1} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_conditional",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={Math.random() > 1 ? true : true} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "for_template",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={`${true}`} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_unary_null",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={!null} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2873],
    },
    Row {
        name: "for_unary_str",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={!\"\"} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2873],
    },
    Row {
        name: "for_unary_plus",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={+true} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_unary_minus",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={!-1} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_unary_bitwise",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={~1} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_unary_typeof",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={typeof 1 === \"number\"} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_unary_void",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={!void 0} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2873],
    },
    Row {
        name: "for_logical_and",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={true && true} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "for_logical_nullish",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={null ?? true} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2871],
    },
    Row {
        name: "for_logical_bool_nullish",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={true ?? false} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2869],
    },
    Row {
        name: "for_logical_void_nullish",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={void 0 ?? true} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2869],
    },
    Row {
        name: "for_logical_str",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={\"a\" || true} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769, 2872],
    },
    Row {
        name: "for_logical_str_empty",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={\"\" || true} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2873],
    },
    Row {
        name: "for_logical_num",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={1 && true} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "for_logical_ill_typed_branch",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={false || (true satisfies false)} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[1360],
    },
    Row {
        name: "for_exact_assertion",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={true as true} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "for_false_assertion",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={true as false} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_nonnull_lit",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={true!} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "for_satisfies_bad",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={true satisfies false} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[1360],
    },
    Row {
        name: "for_satisfies_nested_bad",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={(true satisfies false)} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[1360],
    },
    Row {
        name: "for_satisfies_missing",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={true satisfies Missing} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2304],
    },
    Row {
        name: "for_assert_nonnull",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={(true as boolean | null)!} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_assert_nullish",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={null!} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "for_string",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={\"true\"} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_number",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={1} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2769],
    },
    Row {
        name: "for_unbound",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For keyed={nope} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[2304],
    },
    Row {
        name: "for_expect_error",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For \n  // @ts-expect-error\n  keyed={1} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "for_ignore",
        text: "import { For } from \"solid-js\";\nexport const App = () => <For \n  // @ts-ignore\n  keyed={1} each={[1, 2]}>{(x: number, i: () => number) => <b>{x}:{i()}</b>}</For>;\n",
        tsc: &[],
    },
    Row {
        name: "show_explicit",
        text: "import { Show } from \"solid-js\";\ndeclare const v: () => { n: number } | undefined;\nexport const App = () => <Show when={v()} keyed={true}>{(item) => <b>{String(item)}</b>}</Show>;\n",
        tsc: &[],
    },
    Row {
        name: "show_negation",
        text: "import { Show } from \"solid-js\";\ndeclare const v: () => { n: number } | undefined;\nexport const App = () => <Show when={v()} keyed={!false}>{(item) => <b>{String(item)}</b>}</Show>;\n",
        tsc: &[],
    },
    Row {
        name: "show_explicit_assertion_boolean",
        text: "import { Show } from \"solid-js\";\ndeclare const v: () => { n: number } | undefined;\nexport const App = () => <Show when={v()} keyed={true as boolean}>{(item) => <b>{String(item)}</b>}</Show>;\n",
        tsc: &[2769],
    },
    Row {
        name: "show_unary_null",
        text: "import { Show } from \"solid-js\";\ndeclare const v: () => { n: number } | undefined;\nexport const App = () => <Show when={v()} keyed={!null}>{(item) => <b>{String(item)}</b>}</Show>;\n",
        tsc: &[2873],
    },
    Row {
        name: "show_logical_nullish",
        text: "import { Show } from \"solid-js\";\ndeclare const v: () => { n: number } | undefined;\nexport const App = () => <Show when={v()} keyed={null ?? true}>{(item) => <b>{String(item)}</b>}</Show>;\n",
        tsc: &[2871],
    },
    Row {
        name: "show_satisfies_bad",
        text: "import { Show } from \"solid-js\";\ndeclare const v: () => { n: number } | undefined;\nexport const App = () => <Show when={v()} keyed={true satisfies false}>{(item) => <b>{String(item)}</b>}</Show>;\n",
        tsc: &[1360],
    },
    Row {
        name: "show_string",
        text: "import { Show } from \"solid-js\";\ndeclare const v: () => { n: number } | undefined;\nexport const App = () => <Show when={v()} keyed={\"true\"}>{(item) => <b>{String(item)}</b>}</Show>;\n",
        tsc: &[2769],
    },
    Row {
        name: "show_number",
        text: "import { Show } from \"solid-js\";\ndeclare const v: () => { n: number } | undefined;\nexport const App = () => <Show when={v()} keyed={1}>{(item) => <b>{String(item)}</b>}</Show>;\n",
        tsc: &[2769],
    },
];

/// The `keyed` attribute's span: its name, through its value's closing brace.
fn attribute(text: &str) -> Span {
    let at = text.find("keyed").unwrap();
    let mut end = at + 5;
    if text[end..].starts_with("={") {
        let mut depth = 0;
        for (offset, c) in text[end + 1..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = end + 1 + offset + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    Span::new(at as u32, end as u32)
}

/// Asks both forms at the `keyed` attribute.
struct Probe;

static PROBE: Probe = Probe;

impl Check for Probe {
    fn rule(&self) -> &'static str {
        "probe/ledger"
    }

    fn description(&self) -> &'static str {
        "asks Ask::Rejected at keyed"
    }

    fn needs(&self) -> Needs {
        Needs::JSX.union(Needs::TYPES).union(Needs::COVERAGE)
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let span = attribute(cx.source());
        let plain = cx.diagnostic(span, "non-gate", Vec::new());
        cx.report_unless_rejected(&CODES, span, plain);
        let gated = cx.diagnostic(span, "gate", Vec::new());
        cx.report_where_accepted(&CODES, span, gated);
    }
}

/// The repository's installed package `name` (`packages/compiler/node_modules`), resolved.
fn installed(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../packages/compiler/node_modules")
        .join(name);
    std::fs::canonicalize(&path).unwrap_or_else(|_| {
        panic!(
            "{} is not installed: run `pnpm install --frozen-lockfile` at the repository root",
            path.display()
        )
    })
}

#[cfg(unix)]
fn link(target: &Path, at: &Path) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(target, at).unwrap();
}

#[cfg(windows)]
fn link(target: &Path, at: &Path) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::os::windows::fs::symlink_dir(target, at).unwrap();
}

#[test]
fn rejected_agrees_with_the_tsc_ledger() {
    let root = std::env::temp_dir().join(format!("solid-types-ledger-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    std::fs::write(
        root.join("tsconfig.json"),
        r#"{ "compilerOptions": { "strict": true, "noEmit": true, "jsx": "preserve", "jsxImportSource": "@solidjs/web", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true }, "include": ["src"] }"#,
    )
    .unwrap();
    // A repository: the workspace's programs are all known, so no proves a span unreported.
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    link(&installed("solid-js"), &root.join("node_modules/solid-js"));
    link(
        &installed("@solidjs/web"),
        &root.join("node_modules/@solidjs/web"),
    );
    let files: Vec<(String, String)> = ROWS
        .iter()
        .map(|row| {
            let path = root.join(format!("src/{}.tsx", row.name));
            std::fs::write(&path, row.text).unwrap();
            (path.to_string_lossy().into_owned(), row.text.to_owned())
        })
        .collect();
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let mut project = Project::with_checks(
        resolver,
        Checks {
            rules: vec![RuleSetting::new(&PROBE, Severity::Warning)],
            project_rules: Vec::new(),
            ..Checks::default()
        },
    );
    project.update_many_owned(files.clone());
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    let mut wrong = Vec::new();
    for (row, (path, _)) in ROWS.iter().zip(&files) {
        let file = project.graph().file(path).unwrap();
        let mut shown: Vec<String> = project
            .diagnostics(file)
            .iter()
            .map(|diagnostic| diagnostic.message.clone())
            .collect();
        shown.sort();
        let expected: Vec<String> = if row.tsc.is_empty() {
            vec!["gate".to_owned(), "non-gate".to_owned()]
        } else {
            Vec::new()
        };
        if shown != expected {
            wrong.push(format!("{}: tsc {:?}, shown {shown:?}", row.name, row.tsc));
        }
    }
    assert!(
        wrong.is_empty(),
        "rows that disagree with tsc:\n{}",
        wrong.join("\n")
    );
    // One semantic-diagnostics request per file, none unknown.
    assert_eq!(oracle.stats.diagnostics, ROWS.len(), "{:?}", oracle.stats);
    assert_eq!(oracle.stats.unknown, 0, "{:?}", oracle.stats);
    let _ = std::fs::remove_dir_all(&root);
}
