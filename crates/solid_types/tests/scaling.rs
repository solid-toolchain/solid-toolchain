//! The coverage questions' cost grows linearly (facts T steps 2 and 3): the project's plan, the
//! oracle's work and the reply, through a fake tsrs client that answers from tables and counts
//! its requests. Measured at n, 2n and 4n:
//!
//! - files asking `Ask::Checked` in a workspace of `K` checking projects: one source-file
//!   listing per project per batch (the membership index), then per file one default-project
//!   request and one metadata request per project holding it;
//! - `Ask::Rejected` questions in one file: one semantic-diagnostics request, each question a
//!   binary search in the diagnostics indexed by code;
//! - diagnostics per file, the same;
//! - verified fixes in one file (`Ask::Verify`, opus-23 B4): at most `MAX_VERIFIED` overlays
//!   typed, whatever their number, the others unknown (their fixes withheld);
//! - `Ask::Declared` questions (research T3, #171): n files declaring a name each, and a file
//!   declaring the n names it asks about: one alias request per question, one verdict per
//!   declaring file (its membership and one scan of its text, never one per question).
//!
//! Requests and work are counted exactly (`solid_kernel::work`, never timed): the work at n, 2n
//! and 4n grows by the scaling kit's rule (`solid_check/tests/support/scaling.rs`: each step at
//! most 2.2×). `--nocapture` prints the table.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use solid_check::{Check, CheckCx, Needs, RuleSetting};
use solid_kernel::{Severity, Span};
use solid_project::{
    Checks, Lookup, ProgramConfigs, Project, RelativeResolver, Resolution, Resolver, TypeOracle,
};
use solid_types::{ApiClient, TsrsOracle};

/// `report_unless_checked` at each file's start; `report_unless_rejected` (TS2322) at each
/// `/*R*/` marker's next identifier.
struct Probe;

static PROBE: Probe = Probe;

impl Check for Probe {
    fn rule(&self) -> &'static str {
        "probe/coverage"
    }

    fn description(&self) -> &'static str {
        "asks the coverage questions"
    }

    fn needs(&self) -> Needs {
        Needs::JSX.union(Needs::TYPES).union(Needs::COVERAGE)
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let unchecked = cx.diagnostic(Span::new(0, 0), "unchecked", Vec::new());
        cx.report_unless_checked(unchecked);
        let source = cx.source();
        let starts: Vec<usize> = source
            .match_indices("/*R*/")
            .map(|(at, _)| at + 5)
            .collect();
        for token in starts {
            let end = token
                + source[token..]
                    .find(|c: char| !c.is_alphanumeric())
                    .unwrap_or(0);
            let span = Span::new(token as u32, end as u32);
            let diagnostic = cx.diagnostic(span, "not rejected", Vec::new());
            cx.report_unless_rejected(&[2322], span, diagnostic);
        }
        // `/*W*/`: a span from the marker to the end of the text (overlapping wide spans).
        let wide: Vec<usize> = source
            .match_indices("/*W*/")
            .map(|(at, _)| at + 5)
            .collect();
        for token in wide {
            let span = Span::new(token as u32, source.len() as u32);
            let diagnostic = cx.diagnostic(span, "not rejected", Vec::new());
            cx.report_unless_rejected(&[2322], span, diagnostic);
        }
    }
}

/// One report per `/*F*/` marker, its fix (the marker rewritten) verified (`Ask::Verify`): one
/// case per report, as `solid/style-prop` makes them.
struct Fixer;

static FIXER: Fixer = Fixer;

impl Check for Fixer {
    fn rule(&self) -> &'static str {
        "probe/fixer"
    }

    fn description(&self) -> &'static str {
        "offers verified fixes"
    }

    fn needs(&self) -> Needs {
        Needs::JSX.union(Needs::TYPES).union(Needs::COVERAGE)
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let starts: Vec<usize> = cx
            .source()
            .match_indices("/*F*/")
            .map(|(at, _)| at)
            .collect();
        for at in starts {
            let span = Span::new(at as u32, at as u32 + 5);
            let fix = solid_kernel::Suggestion::new(
                "rewrite",
                vec![solid_kernel::Edit::new(span, "/*G*/")],
            )
            .verified();
            cx.report(span, "fixable", vec![fix]);
        }
    }
}

/// `K` checking projects `/w/p<i>/tsconfig.json`, each holding the files under `/w/p<i>/`.
struct Universe {
    relative: RelativeResolver,
    projects: usize,
}

impl Resolver for Universe {
    fn resolve(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
        self.relative.resolve(importer, specifier, files)
    }

    fn program_configs(&self) -> Option<Arc<ProgramConfigs>> {
        let configs: Vec<String> = (0..self.projects)
            .map(|at| format!("/w/p{at}/tsconfig.json"))
            .collect();
        Some(Arc::new(ProgramConfigs {
            programs: configs.clone(),
            programs_complete: true,
            run: None,
            configs,
            bases: Vec::new(),
            complete: true,
            caches: Vec::new(),
            searched: vec!["/w/".to_owned()],
            listed: true,
            digest: 1,
            inferred: solid_project::InferredProject::Absent,
            one_shot: false,
        }))
    }
}

/// The fake tsrs: projects by directory, the files given, `diagnostics` TS2322s per file (one
/// every 7 UTF-16 units, so half the markers' tokens are hit).
struct Fake {
    projects: usize,
    /// The last snapshot made: an update layering a file (`Ask::Verify`) makes a new one.
    snapshots: u64,
    files: Arc<Vec<String>>,
    diagnostics: usize,
    requests: Arc<AtomicUsize>,
    by_method: Arc<Mutex<Vec<String>>>,
}

fn project(at: usize) -> Value {
    let config = format!("/w/p{at}/tsconfig.json");
    json!({
        "id": config,
        // tsrs names a project in requests by its handle (7.1.0-rc.2): one per project.
        "handle": at + 1,
        "configFileName": config,
        "dirty": false,
        "parsedCommandLine": {
            "fileNames": [],
            "options": { "allowJs": true, "checkJs": true },
            "errors": [],
        },
    })
}

fn project_of(path: &str) -> Option<usize> {
    path.strip_prefix("/w/p")?.split('/').next()?.parse().ok()
}

impl ApiClient for Fake {
    fn request(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        self.requests.fetch_add(1, Ordering::Relaxed);
        self.by_method.lock().unwrap().push(method.to_owned());
        Ok(match method {
            "initialize" => Value::Null,
            "createSnapshot" | "updateSnapshot" => {
                if params["changes"]["fileSystem"].is_object() || self.snapshots == 0 {
                    self.snapshots += 1;
                }
                json!({
                    "snapshot": self.snapshots,
                    "projects": (0..self.projects).map(project).collect::<Vec<_>>(),
                })
            }
            "getSyntacticDiagnostics" => json!([]),
            "getDeclarationEmit" => json!({
                "emitSkipped": false,
                "diagnostics": [],
                "outputFiles": [{ "fileName": "t.d.ts", "text": "export {};\n" }],
            }),
            "release" => Value::Null,
            "getDefaultProjectForFile" => {
                project_of(params["file"].as_str().unwrap()).map_or(Value::Null, project)
            }
            "getSourceFileNames" => {
                let at = usize::try_from(params["project"].as_u64().unwrap()).unwrap() - 1;
                let prefix = format!("/w/p{at}/");
                json!(
                    self.files
                        .iter()
                        .filter(|file| file.starts_with(&prefix))
                        .collect::<Vec<_>>()
                )
            }
            "getSourceFileMetadata" => json!({ "isFromExternalLibrary": false }),
            // Each an import of a name its own file declares.
            "getSymbolsAtPositions" => {
                let target = params["file"].as_str().unwrap();
                json!(
                    params["positions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|_| json!({ "name": "x", "flags": 1u64 << 21, "reference": { "target": target } }))
                        .collect::<Vec<_>>()
                )
            }
            "getAliasedSymbol" => json!({
                "name": "x",
                "flags": 2,
                "declarations": [format!("1.260.#1.{}", params["symbol"]["target"].as_str().unwrap())],
            }),
            "getSemanticDiagnostics" => json!(
                (0..self.diagnostics)
                    .map(|at| json!({ "code": 2322, "pos": at * 7, "end": at * 7 + 1 }))
                    .collect::<Vec<_>>()
            ),
            _ => return Err(format!("unexpected {method}")),
        })
    }
}

struct Measured {
    work: u64,
    requests: usize,
}

/// One type pass over `files` (loaded first, not counted): its work (`solid_kernel::work`) and
/// the requests the client received.
fn measure(files: &[(String, String)], projects: usize, diagnostics: usize) -> Measured {
    measure_with(&PROBE, files, projects, diagnostics).0
}

/// [`measure`] with the rule `check`; the oracle's statistics too.
fn measure_with(
    check: &'static dyn Check,
    files: &[(String, String)],
    projects: usize,
    diagnostics: usize,
) -> (Measured, solid_types::Stats) {
    {
        let mut p = Project::with_checks(
            Universe {
                relative: RelativeResolver::default(),
                projects,
            },
            Checks {
                rules: vec![RuleSetting::new(check, Severity::Warning)],
                project_rules: Vec::new(),
                ..Checks::default()
            },
        );
        p.update_many(
            files
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_str())),
        );
        let requests = Arc::new(AtomicUsize::new(0));
        let paths = Arc::new(
            files
                .iter()
                .map(|(path, _)| path.clone())
                .collect::<Vec<_>>(),
        );
        let counted = Arc::clone(&requests);
        let mut oracle = TsrsOracle::new(
            "/w",
            "fake",
            Box::new(move |_| {
                Ok(Box::new(Fake {
                    projects,
                    snapshots: 0,
                    files: Arc::clone(&paths),
                    diagnostics,
                    requests: Arc::clone(&counted),
                    by_method: Arc::default(),
                }) as Box<dyn ApiClient>)
            }),
        );
        let (work, ()) = solid_kernel::work::counted(|| {
            let batch = p.type_plan();
            let reply = oracle.answer(&batch);
            assert!(reply.is_ok(), "{reply:?}");
            p.apply_types(&batch, reply);
        });
        let requests = requests.load(Ordering::Relaxed);
        (Measured { work, requests }, oracle.stats.clone())
    }
}

/// `Ask::Declared` at each `/*D*/` marker's next identifier.
struct Declarer;

static DECLARER: Declarer = Declarer;

impl Check for Declarer {
    fn rule(&self) -> &'static str {
        "probe/declared"
    }

    fn description(&self) -> &'static str {
        "asks where names are declared"
    }

    fn needs(&self) -> Needs {
        Needs::JSX.union(Needs::TYPES)
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let source = cx.source();
        let starts: Vec<usize> = source
            .match_indices("/*D*/")
            .map(|(at, _)| at + 5)
            .collect();
        for token in starts {
            let end = token
                + source[token..]
                    .find(|c: char| !c.is_alphanumeric())
                    .unwrap_or(0);
            let span = Span::new(token as u32, end as u32);
            let diagnostic = cx.diagnostic(span, "declared", Vec::new());
            cx.ask(
                vec![solid_check::types::Question::new(
                    solid_check::types::Ask::Declared,
                    span,
                )],
                Some(diagnostic),
                None,
                None,
            );
        }
    }
}

/// `count` JavaScript files each declaring a name it asks about, and a file declaring the
/// `count` names it asks about ([`Declarer`]).
fn declarations(count: usize) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = (0..count)
        .map(|at| {
            (
                format!("/w/p0/src/f{at}.js"),
                format!("export const /*D*/v{at} = {at};\n"),
            )
        })
        .collect();
    let mut text = String::from("const ");
    for at in 0..count {
        text.push_str(&format!("/*D*/a{at} = 1, "));
    }
    text.push_str("z = 0;\nexport {};\n");
    files.push(("/w/p0/src/t.ts".to_owned(), text));
    files
}

/// `count` verified fixes in one file ([`Fixer`]).
fn fixes(count: usize) -> Vec<(String, String)> {
    let mut text = String::from("const ");
    for at in 0..count {
        text.push_str(&format!("/*F*/a{at} = 1, "));
    }
    text.push_str("z = 0;\nexport {};\n");
    vec![("/w/p0/src/t.ts".to_owned(), text)]
}

fn js_files(count: usize, projects: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|at| {
            (
                format!("/w/p{}/src/f{at}.js", at % projects),
                format!("export const v{at} = {at};\n"),
            )
        })
        .collect()
}

fn markers(count: usize) -> Vec<(String, String)> {
    let mut text = String::from("const ");
    for at in 0..count {
        text.push_str(&format!("/*R*/a{at} = 1, "));
    }
    text.push_str("z = 0;\nexport {};\n");
    vec![("/w/p0/src/t.ts".to_owned(), text)]
}

/// `count` overlapping spans, each from its marker to the end of a non-ASCII text (sol-pr42
/// P1: each span's end converted to UTF-16 in the same sweep as the starts, not by a walk of the
/// span).
fn wide_markers(count: usize) -> Vec<(String, String)> {
    let mut text = String::from("const ");
    for at in 0..count {
        text.push_str(&format!("/*W*/é{at} = \"日本語\", "));
    }
    text.push_str("z = 0;\nexport {};\n");
    vec![("/w/p0/src/t.ts".to_owned(), text)]
}

fn row(name: &str, n: usize, runs: [Measured; 3]) {
    let scaling = scaling::Scaling {
        n,
        counts: runs.each_ref().map(|run| run.work),
    };
    println!(
        "| {name} | {n} / {} / {} | {} / {} / {} | {} / {} / {} |",
        2 * n,
        4 * n,
        runs[0].work,
        runs[1].work,
        runs[2].work,
        runs[0].requests,
        runs[1].requests,
        runs[2].requests
    );
    eprintln!("scaling: {name} | {scaling}");
    assert!(runs[0].work > 0, "{name}: no work counted");
    assert!(
        scaling
            .ratios()
            .into_iter()
            .all(|ratio| ratio <= scaling::MAX_RATIO),
        "{name} is super-linear: n | W(n) | W(2n) | W(4n) | ratios = {scaling}"
    );
}

#[test]
fn coverage_questions_scale_linearly() {
    println!("| what | n / 2n / 4n | pass work | requests |");
    println!("| --- | --- | --- | --- |");
    const PROJECTS: usize = 8;
    let n = 400;
    let runs = [n, 2 * n, 4 * n].map(|count| measure(&js_files(count, PROJECTS), PROJECTS, 0));
    // Requests: per batch a few (initialize, the snapshot, one listing per project), per file
    // two (its default project, its one holding project's metadata).
    let fixed = runs[0].requests - 2 * n;
    for (at, count) in [n, 2 * n, 4 * n].into_iter().enumerate() {
        assert_eq!(runs[at].requests, fixed + 2 * count, "files {count}");
    }
    assert_eq!(
        fixed,
        2 + PROJECTS,
        "initialize, createSnapshot, a listing per project"
    );
    row("files asking `Ask::Checked` (8 projects)", n, runs);

    let n = 1_000;
    let runs = [n, 2 * n, 4 * n].map(|count| measure(&markers(count), 1, 1_000));
    // One semantic-diagnostics request, whatever the number of questions.
    assert!(runs.iter().all(|run| run.requests == runs[0].requests));
    row(
        "`Ask::Rejected` questions in one file (1,000 diagnostics)",
        n,
        runs,
    );

    let n = 1_000;
    let runs = [n, 2 * n, 4 * n].map(|count| measure(&wide_markers(count), 1, 10));
    assert!(runs.iter().all(|run| run.requests == runs[0].requests));
    row(
        "overlapping wide `Ask::Rejected` spans, non-ASCII (10 diagnostics)",
        n,
        runs,
    );

    let n = 4_000;
    let runs = [n, 2 * n, 4 * n].map(|count| measure(&markers(500), 1, count));
    assert!(runs.iter().all(|run| run.requests == runs[0].requests));
    row("diagnostics in one file (500 questions)", n, runs);
}

/// opus-23 B4: a file with n verified fixes types at most `MAX_VERIFIED` overlays (each a copy
/// and a check of the whole file): the requests stay constant and the work linear, where one
/// overlay per fix made the pass quadratic.
#[test]
fn verified_fixes_cost_a_bounded_number_of_overlays() {
    let n = 200;
    let runs = [n, 2 * n, 4 * n].map(|count| measure_with(&FIXER, &fixes(count), 1, 0));
    for (run, stats) in &runs {
        assert_eq!(stats.verified, solid_types::MAX_VERIFIED, "{stats:?}");
        assert_eq!(
            stats.verify_over_budget + stats.verified,
            stats.questions,
            "{stats:?}"
        );
        assert_eq!(run.requests, runs[0].0.requests);
    }
    row("verified fixes in one file", n, runs.map(|(run, _)| run));
}

/// Research T3's declaration form (#171): `Ask::Declared` questions cost one alias request each
/// and one verdict per declaring file, every answer yes (each file a checking project holds, no
/// `declare`).
#[test]
fn declared_questions_scale_linearly() {
    let n = 200;
    let runs = [n, 2 * n, 4 * n].map(|count| measure_with(&DECLARER, &declarations(count), 1, 0));
    for (at, (_, stats)) in runs.iter().enumerate() {
        let count = n << at;
        assert_eq!(stats.questions, 2 * count, "{stats:?}");
        assert_eq!(stats.yes, 2 * count, "{stats:?}");
    }
    row(
        "`Ask::Declared` questions over as many declaring files",
        n,
        runs.map(|(run, _)| run),
    );
}

/// The rsvelte rule: TypeScript's answers are computed at most once per file per run. A second
/// batch asking the same files, with nothing changed, sends no diagnostics or membership request
/// again (and answers the same); a batch carrying a changed file asks again.
#[test]
fn a_run_asks_typescript_once_per_file() {
    let mut files = js_files(4, 2);
    files.extend(markers(3));
    let mut p = Project::with_checks(
        Universe {
            relative: RelativeResolver::default(),
            projects: 2,
        },
        Checks {
            rules: vec![RuleSetting::new(&PROBE, Severity::Warning)],
            project_rules: Vec::new(),
            ..Checks::default()
        },
    );
    p.update_many(
        files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let requests = Arc::new(AtomicUsize::new(0));
    let methods: Arc<Mutex<Vec<String>>> = Arc::default();
    let paths = Arc::new(
        files
            .iter()
            .map(|(path, _)| path.clone())
            .collect::<Vec<_>>(),
    );
    let (counted, logged) = (Arc::clone(&requests), Arc::clone(&methods));
    let mut oracle = TsrsOracle::new(
        "/w",
        "fake",
        Box::new(move |_| {
            Ok(Box::new(Fake {
                projects: 2,
                snapshots: 0,
                files: Arc::clone(&paths),
                diagnostics: 10,
                requests: Arc::clone(&counted),
                by_method: Arc::clone(&logged),
            }) as Box<dyn ApiClient>)
        }),
    );
    let batch = p.type_plan();
    let first = oracle.answer(&batch).unwrap();
    let asked = |name: &str| {
        methods
            .lock()
            .unwrap()
            .iter()
            .filter(|method| *method == name)
            .count()
    };
    let (diagnostics, listings, metadata) = (
        asked("getSemanticDiagnostics"),
        asked("getSourceFileNames"),
        asked("getSourceFileMetadata"),
    );
    assert_eq!((diagnostics, listings, metadata), (1, 2, 4));
    let second = oracle.answer(&batch).unwrap();
    assert_eq!(first.answers, second.answers);
    assert_eq!(
        (
            asked("getSemanticDiagnostics"),
            asked("getSourceFileNames"),
            asked("getSourceFileMetadata")
        ),
        (diagnostics, listings, metadata),
        "nothing asked again"
    );
    // A file changed: everything it may affect is asked again.
    let mut changed = batch.clone();
    changed.changed = vec![files[0].0.clone()];
    oracle.answer(&changed).unwrap();
    assert_eq!(asked("getSemanticDiagnostics"), 2 * diagnostics);
    assert_eq!(asked("getSourceFileNames"), 2 * listings);
}
