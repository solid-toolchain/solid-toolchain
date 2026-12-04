//! TypeScript coverage through the type layer (ARCHITECTURE.md D12, facts T steps 2 and 3) with a
//! fake oracle: `Ask::Checked` (does a program check the file) and `Ask::Rejected` (does
//! TypeScript report one of these codes here), as a rule asks them through `CheckCx`, which
//! files ask, what the batch carries (the configs to open), what makes a membership answer stale
//! (an import added or removed in another file, a reference the graph does not see, a config
//! event, a reply planned before such an edit), and the disk cache.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use solid_check::types::{Answer, Ask};
use solid_check::{Check, CheckCx, Needs, RuleSetting};
use solid_kernel::{Severity, Span};
use solid_project::cache::MemoryStore;
use solid_project::{
    Checks, Lookup, ProgramConfigs, Project, RelativeResolver, Resolution, Resolver, TypeBatch,
    TypeOracle, TypeReply,
};

/// A rule that asks both questions: `report_unless_checked` at every file's start (`unchecked`),
/// and `report_unless_rejected` at the token after each `/*R:<codes>*/` marker.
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
        for (marker, gate) in [("/*R:", false), ("/*G:", true)] {
            let mut at = 0;
            while let Some(found) = source[at..].find(marker) {
                let start = at + found + 4;
                let close = start + source[start..].find("*/").unwrap();
                let codes: Vec<u32> = source[start..close]
                    .split(',')
                    .map(|code| code.parse().unwrap())
                    .collect();
                let token = close + 2;
                let end = token
                    + source[token..]
                        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                        .unwrap_or(source.len() - token);
                let span = Span::new(token as u32, end as u32);
                if gate {
                    let diagnostic = cx.diagnostic(span, "accepted", Vec::new());
                    cx.report_where_accepted(&codes, span, diagnostic);
                } else {
                    let diagnostic = cx.diagnostic(span, "not rejected", Vec::new());
                    cx.report_unless_rejected(&codes, span, diagnostic);
                }
                at = close;
            }
        }
    }
}

fn checks() -> Checks {
    Checks {
        rules: vec![RuleSetting::new(&PROBE, Severity::Warning)],
        project_rules: Vec::new(),
        ..Checks::default()
    }
}

/// A resolver that knows the workspace's checking configs: [`RelativeResolver`] plus a fixed
/// universe, whose digest a test can change.
#[derive(Default)]
struct Universe {
    relative: RelativeResolver,
    digest: AtomicU64,
    asked: AtomicU64,
    complete: Mutex<bool>,
    inferred: Mutex<solid_project::InferredProject>,
    /// A live host's universe (not `one_shot`).
    live: AtomicBool,
    /// A universe whose digest may miss a file a program takes (not `listed`).
    unlisted: AtomicBool,
}

impl Resolver for Universe {
    fn resolve(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
        self.relative.resolve(importer, specifier, files)
    }

    fn program_configs(&self) -> Option<Arc<ProgramConfigs>> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        let complete = *self.complete.lock().unwrap();
        Some(Arc::new(ProgramConfigs {
            configs: vec!["/p/tsconfig.json".to_owned()],
            bases: Vec::new(),
            complete,
            programs: vec!["/p/tsconfig.json".to_owned()],
            programs_complete: complete,
            run: None,
            caches: Vec::new(),
            searched: vec!["/p/".to_owned()],
            listed: !self.unlisted.load(Ordering::Relaxed),
            digest: u128::from(self.digest.load(Ordering::Relaxed)),
            inferred: *self.inferred.lock().unwrap(),
            one_shot: !self.live.load(Ordering::Relaxed),
        }))
    }
}

fn universe() -> Universe {
    Universe {
        complete: Mutex::new(true),
        ..Universe::default()
    }
}

/// A request as the fake saw it: its path, and each question as `<ask> <token>`.
type Asked = (String, Vec<String>);

/// Answers `Ask::Checked` yes for the paths in `held`, no for the others when the batch carries
/// the configs (unknown without them); `Ask::Rejected` yes at the tokens in `rejected`. Records
/// each request's path and questions.
#[derive(Default)]
struct Fake {
    held: Rc<RefCell<BTreeSet<String>>>,
    rejected: BTreeSet<String>,
    asked: Rc<RefCell<Vec<Asked>>>,
    programs: Rc<RefCell<Vec<Option<Vec<String>>>>>,
    /// What the programs read ([`TypeReply::inputs`]), and since when.
    inputs: Vec<String>,
    read_since: Option<std::time::SystemTime>,
    /// The files whose answers it marks volatile (not kept).
    volatile: Vec<&'static str>,
}

impl TypeOracle for Fake {
    fn identity(&self) -> String {
        "fake".to_owned()
    }

    fn answer(&mut self, batch: &TypeBatch) -> Result<TypeReply, String> {
        self.programs.borrow_mut().push(
            batch
                .programs
                .as_ref()
                .map(|programs| programs.configs.clone()),
        );
        let mut reply = TypeReply::default();
        for request in &batch.requests {
            let mut asked = Vec::new();
            let answers = request
                .questions
                .iter()
                .map(|question| {
                    let token =
                        &request.text[question.span.start as usize..question.span.end as usize];
                    asked.push(format!("{} {token}", question.ask.as_str()));
                    match question.ask {
                        Ask::Checked if self.held.borrow().contains(&request.path) => Answer::Yes,
                        Ask::Checked if batch.programs.is_some() => Answer::No,
                        Ask::Rejected(_) if self.rejected.contains(token) => Answer::Yes,
                        Ask::Rejected(_) => Answer::No,
                        _ => Answer::Unknown,
                    }
                })
                .collect();
            self.asked.borrow_mut().push((request.path.clone(), asked));
            if self.volatile.contains(&request.path.as_str()) {
                reply.volatile.insert(reply.answers.len());
            }
            reply.answers.push(Some(answers));
        }
        reply.inputs = self.inputs.clone();
        reply.read_since = self.read_since;
        Ok(reply)
    }
}

fn pass<R: Resolver>(project: &mut Project<R>, oracle: &mut Fake) -> TypeBatch {
    let batch = project.type_plan();
    let reply = if batch.requests.is_empty() {
        Ok(TypeReply::default())
    } else {
        oracle.answer(&batch)
    };
    project.apply_types(&batch, reply);
    batch
}

fn shown<R: Resolver>(project: &Project<R>, path: &str) -> Vec<String> {
    let file = project.graph().file(path).unwrap();
    let text = project.text(file).unwrap();
    project
        .diagnostics(file)
        .iter()
        .map(|diagnostic| {
            let token = &text[diagnostic.span.start as usize..diagnostic.span.end as usize];
            format!("{} {token}", diagnostic.message)
        })
        .collect()
}

fn paths(batch: &TypeBatch) -> Vec<&str> {
    batch
        .requests
        .iter()
        .map(|request| request.path.as_str())
        .collect()
}

fn project_with<R: Resolver>(resolver: R, files: &[(&str, &str)]) -> Project<R> {
    let mut project = Project::with_checks(resolver, checks());
    project.update_many(files.iter().copied());
    project
}

/// `Ask::Checked` is asked only for JavaScript whose pragma, dialect and host coverage leave it
/// unknown; the batch then carries the configs to open. The rule reports only on no: a run
/// without a type layer, or an unknown answer, reports nothing.
#[test]
fn membership_is_asked_only_where_nothing_else_tells() {
    let mut p = project_with(
        universe(),
        &[
            ("/p/a.js", "export const a = 1;\n"),
            ("/p/b.ts", "export const b = 1;\n"),
            ("/p/c.js", "// @ts-nocheck\nexport const c = 1;\n"),
            ("/p/d.js", "// @ts-check\nexport const d = 1;\n"),
        ],
    );
    // Without answers: the pragma's unchecked file only.
    assert!(shown(&p, "/p/a.js").is_empty());
    assert!(shown(&p, "/p/b.ts").is_empty());
    assert_eq!(shown(&p, "/p/c.js"), ["unchecked "]);
    assert!(shown(&p, "/p/d.js").is_empty());
    let mut oracle = Fake::default();
    let batch = pass(&mut p, &mut oracle);
    assert_eq!(paths(&batch), ["/p/a.js"]);
    assert_eq!(batch.requests[0].questions.len(), 1);
    assert_eq!(batch.requests[0].questions[0].ask, Ask::Checked);
    assert_eq!(
        *oracle.programs.borrow(),
        [Some(vec!["/p/tsconfig.json".to_owned()])]
    );
    assert_eq!(shown(&p, "/p/a.js"), ["unchecked "]);
    assert!(pass(&mut p, &mut oracle).requests.is_empty());

    // Held: yes, nothing reported.
    let mut p = project_with(universe(), &[("/p/a.js", "export const a = 1;\n")]);
    let mut oracle = Fake::default();
    oracle.held.borrow_mut().insert("/p/a.js".to_owned());
    pass(&mut p, &mut oracle);
    assert!(shown(&p, "/p/a.js").is_empty());

    // No universe (`--no-resolve`, a resolver that reads no configs): the batch carries none,
    // and the oracle proves nothing unchecked.
    let mut p = project_with(
        RelativeResolver::default(),
        &[("/p/a.js", "export const a = 1;\n")],
    );
    let mut oracle = Fake::default();
    let batch = pass(&mut p, &mut oracle);
    assert_eq!(paths(&batch), ["/p/a.js"]);
    assert!(batch.programs.is_none());
    assert!(shown(&p, "/p/a.js").is_empty());

    // A file that asks `Ask::Rejected` reads the universe too (rev-pr42 B1: every program
    // holding the file is asked, and no needs them all), with the host's files.
    let resolver = universe();
    let mut p = project_with(resolver, &[("/p/t.ts", "const x = /*R:2322*/y;\n")]);
    let batch = pass(&mut p, &mut Fake::default());
    assert!(batch.programs.is_some());
    assert_eq!(
        batch.tracked.as_deref().map(Vec::as_slice),
        Some(&["/p/t.ts".to_owned()][..])
    );
    assert!(p.graph().resolver().asked.load(Ordering::Relaxed) > 0);
}

/// Program membership goes stale when another file adds or removes an import of the file
/// (gate2-pr32 §1's sibling import, both ways), and when an edit elsewhere references it in a way
/// the import graph does not record (a JSDoc `@import`, a `require`); not on a body edit.
#[test]
fn an_import_added_or_removed_elsewhere_asks_membership_again() {
    let main = "export const m = 1;\n";
    let mut p = project_with(
        universe(),
        &[
            ("/p/main.js", main),
            ("/p/other.js", "export const o = 1;\n"),
        ],
    );
    let mut oracle = Fake::default();
    oracle.held.borrow_mut().insert("/p/main.js".to_owned());
    pass(&mut p, &mut oracle);
    assert!(shown(&p, "/p/main.js").is_empty());
    assert_eq!(shown(&p, "/p/other.js"), ["unchecked "]);

    // A body edit: the import graph is the same, nothing is asked again.
    p.update("/p/main.js", "export const m = 2;\n");
    let batch = pass(&mut p, &mut oracle);
    assert_eq!(paths(&batch), ["/p/main.js"], "only the edited file");

    // An import of `other.js` added in `main.js`: `other.js` asks again (now held).
    oracle.held.borrow_mut().insert("/p/other.js".to_owned());
    p.update("/p/main.js", "import './other.js';\nexport const m = 2;\n");
    assert_eq!(
        shown(&p, "/p/other.js"),
        ["unchecked "],
        "provisional until asked"
    );
    let batch = pass(&mut p, &mut oracle);
    assert!(
        paths(&batch).contains(&"/p/other.js"),
        "{:?}",
        paths(&batch)
    );
    assert!(shown(&p, "/p/other.js").is_empty());

    // Removed: asks again (no longer held).
    oracle.held.borrow_mut().remove("/p/other.js");
    p.update("/p/main.js", "export const m = 2;\n");
    let batch = pass(&mut p, &mut oracle);
    assert!(
        paths(&batch).contains(&"/p/other.js"),
        "{:?}",
        paths(&batch)
    );
    assert_eq!(shown(&p, "/p/other.js"), ["unchecked "]);

    // References the graph does not record: a JSDoc `@import`, a `require`, an `import()` type,
    // a triple-slash reference, added and removed.
    for reference in [
        "/** @import { O } from './other.js' */\n",
        "const o = require('./other.js');\n",
        "/** @type {import ('./other.js').O} */\nlet o;\n",
        // A comment between `import` and `(` (sol-pr42 P1).
        "export type Ref = import /* gap */ ('./other.js').O;\n",
        "/// <reference path=\"./other.js\" />\n",
    ] {
        oracle.held.borrow_mut().insert("/p/other.js".to_owned());
        p.update("/p/main.js", &format!("{reference}export const m = 2;\n"));
        let batch = pass(&mut p, &mut oracle);
        assert!(
            paths(&batch).contains(&"/p/other.js"),
            "{reference}: {:?}",
            paths(&batch)
        );
        assert!(shown(&p, "/p/other.js").is_empty(), "{reference}");
        oracle.held.borrow_mut().remove("/p/other.js");
        p.update("/p/main.js", "export const m = 2;\n");
        let batch = pass(&mut p, &mut oracle);
        assert!(
            paths(&batch).contains(&"/p/other.js"),
            "{reference} removed: {:?}",
            paths(&batch)
        );
        assert_eq!(shown(&p, "/p/other.js"), ["unchecked "], "{reference}");
    }

    // An unresolved import added (a `paths` alias TypeScript may resolve): asks again too.
    p.update(
        "/p/main.js",
        "import '@alias/other';\nexport const m = 2;\n",
    );
    let batch = pass(&mut p, &mut oracle);
    assert!(
        paths(&batch).contains(&"/p/other.js"),
        "{:?}",
        paths(&batch)
    );

    // A new file importing it (the file set changed): asks again.
    oracle.held.borrow_mut().insert("/p/other.js".to_owned());
    p.update("/p/third.js", "import './other.js';\n");
    let batch = pass(&mut p, &mut oracle);
    assert!(
        paths(&batch).contains(&"/p/other.js"),
        "{:?}",
        paths(&batch)
    );
    assert!(shown(&p, "/p/other.js").is_empty());

    // That file removed: asks again.
    oracle.held.borrow_mut().remove("/p/other.js");
    p.remove("/p/third.js");
    let batch = pass(&mut p, &mut oracle);
    assert!(
        paths(&batch).contains(&"/p/other.js"),
        "{:?}",
        paths(&batch)
    );
    assert_eq!(shown(&p, "/p/other.js"), ["unchecked "]);
}

/// A config event (anything the coverage hears: `Project::invalidate`) asks membership again.
#[test]
fn a_config_event_asks_membership_again() {
    let mut p = project_with(universe(), &[("/p/a.js", "export const a = 1;\n")]);
    let mut oracle = Fake::default();
    pass(&mut p, &mut oracle);
    assert_eq!(shown(&p, "/p/a.js"), ["unchecked "]);
    assert!(pass(&mut p, &mut oracle).requests.is_empty());
    oracle.held.borrow_mut().insert("/p/a.js".to_owned());
    p.invalidate(&["/p/tsconfig.json"]);
    let batch = pass(&mut p, &mut oracle);
    assert_eq!(paths(&batch), ["/p/a.js"]);
    assert!(shown(&p, "/p/a.js").is_empty());
}

/// A reply planned before an import edit elsewhere is provisional: the file asks again.
#[test]
fn a_reply_planned_before_an_import_edit_is_provisional() {
    let mut p = project_with(
        universe(),
        &[
            ("/p/main.js", "export const m = 1;\n"),
            ("/p/other.js", "export const o = 1;\n"),
        ],
    );
    let mut oracle = Fake::default();
    let batch = p.type_plan();
    let reply = oracle.answer(&batch);
    // Meanwhile `main.js` imports `other.js`, which a checking program holds from now on.
    p.update("/p/main.js", "import './other.js';\nexport const m = 1;\n");
    p.apply_types(&batch, reply);
    assert!(p.wants_types());
    oracle.held.borrow_mut().insert("/p/other.js".to_owned());
    let batch = pass(&mut p, &mut oracle);
    assert!(
        paths(&batch).contains(&"/p/other.js"),
        "{:?}",
        paths(&batch)
    );
    assert!(shown(&p, "/p/other.js").is_empty());
}

/// `Ask::Rejected`: the rule reports where TypeScript does not report the codes there (no) and
/// where nothing answers (unknown), not where it does (yes). One request per file, whatever the
/// number of questions.
#[test]
fn rejected_leaves_to_typescript_what_it_reports() {
    let text = "const a = /*R:2322*/x + /*R:2304,2322*/y + /*R:2345*/z;\n";
    let mut p = project_with(RelativeResolver::default(), &[("/p/t.ts", text)]);
    // Fast facts: every one.
    assert_eq!(
        shown(&p, "/p/t.ts"),
        ["not rejected x", "not rejected y", "not rejected z"]
    );
    let mut oracle = Fake {
        rejected: ["x", "z"].into_iter().map(str::to_owned).collect(),
        ..Fake::default()
    };
    let batch = pass(&mut p, &mut oracle);
    assert_eq!(batch.requests.len(), 1);
    let mut asked = oracle.asked.borrow()[0].1.clone();
    asked.sort();
    assert_eq!(
        asked,
        ["rejected:2304,2322 y", "rejected:2322 x", "rejected:2345 z"]
    );
    assert_eq!(shown(&p, "/p/t.ts"), ["not rejected y"]);
}

/// The disk cache: membership and `Ask::Rejected` answers (read in every program holding the
/// file) are kept under the configs' digest and every project file's text: a warm run with
/// nothing changed asks nothing; an edit of any other file, or another universe, asks them
/// again.
#[test]
fn coverage_answers_persist_in_the_disk_cache() {
    let store = Arc::new(MemoryStore::new());
    let files = [
        ("/p/a.js", "export const a = 1;\n"),
        ("/p/t.ts", "const v = /*R:2322*/x;\n"),
        ("/p/u.ts", "export const u = 1;\n"),
    ];
    let open = |files: &[(&str, &str)], digest: u64| {
        let resolver = universe();
        resolver.digest.store(digest, Ordering::Relaxed);
        let mut p = Project::with_checks(resolver, checks());
        p.set_store(Some(store.clone()));
        p.update_many(files.iter().copied());
        p.set_type_env(7);
        p
    };
    let rejecting = || Fake {
        rejected: ["x"].into_iter().map(str::to_owned).collect(),
        ..Fake::default()
    };
    let mut first = open(&files, 1);
    let batch = pass(&mut first, &mut rejecting());
    assert_eq!(paths(&batch), ["/p/a.js", "/p/t.ts"]);
    assert_eq!(shown(&first, "/p/a.js"), ["unchecked "]);
    assert!(shown(&first, "/p/t.ts").is_empty());

    // Same files, same universe: everything from the cache.
    let mut second = open(&files, 1);
    let mut untouched = Fake::default();
    let batch = pass(&mut second, &mut untouched);
    assert!(batch.requests.is_empty(), "{:?}", paths(&batch));
    assert_eq!(batch.from_cache, 2);
    assert_eq!(shown(&second, "/p/a.js"), ["unchecked "]);
    assert!(shown(&second, "/p/t.ts").is_empty());

    // Another file's text changed (it may import `a.js` or `t.ts` now, into another
    // program): both asked again.
    let mut edited = files;
    edited[2] = ("/p/u.ts", "import './a.js';\nexport const u = 1;\n");
    let mut third = open(&edited, 1);
    let batch = pass(&mut third, &mut rejecting());
    assert_eq!(paths(&batch), ["/p/a.js", "/p/t.ts"]);
    assert_eq!(batch.from_cache, 0);

    // Another universe (a config changed): asked again.
    let mut fourth = open(&files, 2);
    let batch = pass(&mut fourth, &mut rejecting());
    assert_eq!(paths(&batch), ["/p/a.js", "/p/t.ts"]);
}

/// #158: the configs' digest names every file a program may take only as the walk saw it, once.
/// A live host (whose untracked modules come and go unheard) and a universe whose digest may
/// miss a file (`ProgramConfigs::listed` not set: a program reaching outside the search) keep no
/// membership or `Ask::Rejected` answer in the disk cache; the other answers are kept as ever.
#[test]
fn no_membership_answer_is_kept_unless_the_digest_lists_every_file() {
    let files = [
        ("/p/a.js", "export const a = 1;\n"),
        ("/p/t.ts", "const v = /*R:2322*/x;\n"),
    ];
    for (live, unlisted) in [(true, false), (false, true), (false, false)] {
        let store = Arc::new(MemoryStore::new());
        let open = || {
            let resolver = universe();
            resolver.live.store(live, Ordering::Relaxed);
            resolver.unlisted.store(unlisted, Ordering::Relaxed);
            let mut p = Project::with_checks(resolver, checks());
            p.set_store(Some(store.clone()));
            p.update_many(files.iter().copied());
            p.set_type_env(7);
            p
        };
        let mut first = open();
        let batch = pass(&mut first, &mut Fake::default());
        assert_eq!(paths(&batch), ["/p/a.js", "/p/t.ts"]);
        let mut second = open();
        let batch = pass(&mut second, &mut Fake::default());
        let kept = !live && !unlisted;
        assert_eq!(
            batch.from_cache,
            if kept { 2 } else { 0 },
            "{live} {unlisted}"
        );
        assert_eq!(batch.requests.is_empty(), kept, "{live} {unlisted}");
        assert_eq!(shown(&second, "/p/a.js"), ["unchecked "]);
    }
}

/// #164: an answer is kept under what the programs read outside the project, as it was on
/// disk (`TypeReply::inputs`: a `node_modules` declaration file, its package's `package.json`,
/// the `node_modules` directories above), and taken while each still is: an edit of the file,
/// a package added beside it, asks again (the next run keeps the new state). An input gone by
/// the time it is recorded, or no time the oracle started reading, keeps nothing.
#[test]
fn an_answer_is_kept_while_what_it_read_outside_holds() {
    let root = std::env::temp_dir().join(format!("solid-project-outside-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let modules = root.join("node_modules");
    let declaration = modules.join("@types/tp/index.d.ts");
    std::fs::create_dir_all(declaration.parent().unwrap()).unwrap();
    std::fs::write(&declaration, "export type H = string;\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(30));
    let files = [
        ("/p/a.js", "export const a = 1;\n"),
        ("/p/t.ts", "const v = /*R:2322*/x;\n"),
    ];
    let store = Arc::new(MemoryStore::new());
    let open = || {
        let mut p = Project::with_checks(universe(), checks());
        p.set_store(Some(store.clone()));
        p.update_many(files.iter().copied());
        p.set_type_env(7);
        p
    };
    let oracle = |inputs: &[&std::path::Path]| Fake {
        inputs: inputs
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .chain(files.iter().map(|(path, _)| (*path).to_owned()))
            .collect(),
        read_since: Some(std::time::SystemTime::now()),
        ..Fake::default()
    };
    // Whether a fresh project's pass is answered from the cache, with `inputs` read.
    let cached = |inputs: &[&std::path::Path]| {
        let batch = pass(&mut open(), &mut oracle(inputs));
        assert_eq!(batch.from_cache == 2, batch.requests.is_empty());
        batch.from_cache == 2
    };
    let read = [declaration.as_path()];
    assert!(!cached(&read), "cold");
    assert!(cached(&read), "kept");
    let settle = || std::thread::sleep(std::time::Duration::from_millis(30));
    std::fs::write(&declaration, "export type H = number;\n").unwrap();
    settle();
    assert!(!cached(&read), "the declaration edited");
    assert!(cached(&read), "kept again");
    std::fs::create_dir_all(modules.join("other")).unwrap();
    settle();
    assert!(!cached(&read), "a package added");
    assert!(cached(&read), "kept again");
    std::fs::create_dir_all(modules.join("@types/x")).unwrap();
    settle();
    assert!(!cached(&read), "a scope's package added");
    assert!(cached(&read), "kept again");
    // The package's `package.json` was recorded absent: one appearing asks again.
    std::fs::write(modules.join("@types/tp/package.json"), "{}").unwrap();
    settle();
    assert!(!cached(&read), "its package.json added");
    assert!(cached(&read), "kept again");

    // A run that reads more grows the manifest; what was kept under the earlier generation is
    // still taken. Here `t.ts`'s answer was not kept (volatile), so only it is asked, and its
    // program reads a second package.
    let more = modules.join("more/index.d.ts");
    std::fs::create_dir_all(more.parent().unwrap()).unwrap();
    std::fs::write(&more, "export {};\n").unwrap();
    settle();
    let store = Arc::new(MemoryStore::new());
    let open = || {
        let mut p = Project::with_checks(universe(), checks());
        p.set_store(Some(store.clone()));
        p.update_many(files.iter().copied());
        p.set_type_env(7);
        p
    };
    let mut first = oracle(&read);
    first.volatile = vec!["/p/t.ts"];
    let batch = pass(&mut open(), &mut first);
    assert_eq!(batch.from_cache, 0);
    let both = [declaration.as_path(), more.as_path()];
    let batch = pass(&mut open(), &mut oracle(&both));
    assert_eq!((batch.from_cache, paths(&batch)), (1, vec!["/p/t.ts"]));
    let batch = pass(&mut open(), &mut oracle(&both));
    assert_eq!(batch.from_cache, 2, "both kept, under two generations");
    std::fs::write(&more, "export type M = 1;\n").unwrap();
    settle();
    let batch = pass(&mut open(), &mut oracle(&both));
    assert_eq!(batch.from_cache, 0, "the second package edited");

    // A file read gone by the time it is recorded, or no reading time: nothing kept.
    let store = Arc::new(MemoryStore::new());
    let gone = root.join("node_modules/gone.d.ts");
    let open = || {
        let mut p = Project::with_checks(universe(), checks());
        p.set_store(Some(store.clone()));
        p.update_many(files.iter().copied());
        p.set_type_env(7);
        p
    };
    for _ in 0..2 {
        let batch = pass(&mut open(), &mut oracle(&[gone.as_path()]));
        assert_eq!(batch.from_cache, 0, "an input gone");
    }
    for _ in 0..2 {
        let mut fake = oracle(&read);
        fake.read_since = None;
        let batch = pass(&mut open(), &mut fake);
        assert_eq!(batch.from_cache, 0, "no reading time");
    }
    // Read before it settled (changed after the oracle started): not kept.
    std::fs::write(&declaration, "export type H = boolean;\n").unwrap();
    for _ in 0..2 {
        let mut fake = oracle(&read);
        fake.read_since = Some(std::time::SystemTime::now() - std::time::Duration::from_secs(60));
        let batch = pass(&mut open(), &mut fake);
        assert_eq!(batch.from_cache, 0, "changed while read");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// What a batch's answers read outside the project grows linearly in the programs' files
/// (`solid_project::outside::outside_paths`): each directory above an input is visited once,
/// however many inputs share it. Counted work at n, 2n and 4n inputs: project files in nested
/// directories, and packages' files under a pnpm store.
#[test]
fn outside_inputs_scale_linearly() {
    scaling::assert_linear(
        "the paths a batch's answers read outside the project",
        500,
        |count| {
            (0..count)
                .map(|at| {
                    if at % 2 == 0 {
                        format!("/r/src/d{}/e{}/f{at}.ts", at / 20, at / 5)
                    } else {
                        format!(
                            "/r/node_modules/.pnpm/p{0}@1/node_modules/p{0}/dist/s{1}/f{at}.d.ts",
                            at / 10,
                            at % 3
                        )
                    }
                })
                .collect::<Vec<String>>()
        },
        |inputs| {
            solid_project::outside::outside_paths(inputs, |path| !path.contains("node_modules"))
                .len()
        },
    );
}

/// An incomplete universe still carries its configs (the oracle can prove a file checked), and
/// the oracle answers no only on a complete one: here the fake answers what the batch allows.
#[test]
fn an_incomplete_universe_is_carried_as_such() {
    let resolver = universe();
    *resolver.complete.lock().unwrap() = false;
    let mut p = project_with(resolver, &[("/p/a.js", "export const a = 1;\n")]);
    let batch = p.type_plan();
    let programs = batch.programs.as_ref().unwrap();
    assert!(!programs.complete);
    assert!(!programs.decides("/p/a.js"));
}

/// Membership's invalidation grows linearly in the files holding an answer: an import edit
/// makes them provisional (one pass over them) and the next plan asks them again, keyed once
/// (every project file's path and text, sorted: n log n). Counted work (`solid_kernel::work`),
/// never timed: the edit and the next pass at n, 2n and 4n files.
#[test]
fn membership_invalidation_scales_linearly() {
    /// A project of `count` files with every membership answer held (built outside the count).
    struct Answered {
        project: RefCell<Project<Universe>>,
        oracle: RefCell<Fake>,
        count: usize,
    }
    scaling::assert_linear(
        "membership answers made provisional by an import edit, asked again",
        250,
        |count| {
            let files: Vec<(String, String)> = (0..count)
                .map(|at| {
                    (
                        format!("/p/f{at}.js"),
                        format!("export const v{at} = {at};\n"),
                    )
                })
                .collect();
            let mut p = Project::with_checks(universe(), checks());
            p.set_store(Some(Arc::new(MemoryStore::new())));
            p.update_many(files.iter().map(|(a, b)| (a.as_str(), b.as_str())));
            let mut oracle = Fake::default();
            pass(&mut p, &mut oracle);
            Answered {
                project: RefCell::new(p),
                oracle: RefCell::new(oracle),
                count,
            }
        },
        |answered| {
            let mut p = answered.project.borrow_mut();
            p.update("/p/f0.js", "import './f1.js';\nexport const v0 = 0;\n");
            let batch = pass(&mut p, &mut answered.oracle.borrow_mut());
            // Every file asks again.
            assert_eq!(batch.requests.len(), answered.count);
        },
    );
}

/// The gate form (`CheckCx::report_where_accepted`, FACTS2 T2 point 1): reported only where
/// TypeScript is known not to report the codes there. With no type layer and on an unknown
/// answer, nothing (never a report where `tsc` may report the same span); on no, the report; on
/// yes, nothing. In a file TypeScript does not check, at once and unasked.
#[test]
fn the_gate_form_reports_only_where_typescript_is_known_silent() {
    let text = "const a = /*G:2769*/x + /*G:2769*/y + /*G:2769*/z;\n";
    let mut p = project_with(RelativeResolver::default(), &[("/p/t.ts", text)]);
    // No type layer: nothing.
    assert!(shown(&p, "/p/t.ts").is_empty());
    // `x` rejected (yes), `y` not (no), `z` unknown: only `y`.
    struct Mixed;
    impl TypeOracle for Mixed {
        fn identity(&self) -> String {
            "mixed".to_owned()
        }
        fn answer(&mut self, batch: &TypeBatch) -> Result<TypeReply, String> {
            let mut reply = TypeReply::default();
            for request in &batch.requests {
                reply.answers.push(Some(
                    request
                        .questions
                        .iter()
                        .map(|question| {
                            match &request.text
                                [question.span.start as usize..question.span.end as usize]
                            {
                                "x" => Answer::Yes,
                                "y" => Answer::No,
                                _ => Answer::Unknown,
                            }
                        })
                        .collect(),
                ));
            }
            Ok(reply)
        }
    }
    let batch = p.type_plan();
    assert_eq!(batch.questions(), 3);
    let reply = Mixed.answer(&batch);
    p.apply_types(&batch, reply);
    assert_eq!(shown(&p, "/p/t.ts"), ["accepted y"]);
    // A file TypeScript does not check (its pragma): reported unasked.
    let mut p = project_with(
        RelativeResolver::default(),
        &[(
            "/p/u.js",
            "// @ts-nocheck\nconst a = /*G:2769*/x;\nexport {};\n",
        )],
    );
    assert_eq!(shown(&p, "/p/u.js"), ["unchecked ", "accepted x"]);
    assert!(p.type_plan().requests.is_empty());
}

/// sol-pr42 P1: answers taken from the disk cache reach the host's publication as the oracle's
/// do: `apply_types` reports the files whose results they changed.
#[test]
fn a_cache_hit_reports_what_it_changed() {
    let store = Arc::new(MemoryStore::new());
    let files = [("/p/a.js", "export const a = 1;\n")];
    let open = || {
        let mut p = Project::with_checks(universe(), checks());
        p.set_store(Some(store.clone()));
        p.update_many(files.iter().copied());
        p.set_type_env(7);
        p
    };
    let mut first = open();
    pass(&mut first, &mut Fake::default());
    assert_eq!(shown(&first, "/p/a.js"), ["unchecked "]);
    let mut warm = open();
    assert!(shown(&warm, "/p/a.js").is_empty());
    let batch = warm.type_plan();
    assert!(batch.requests.is_empty());
    let changed = warm.apply_types(&batch, Ok(TypeReply::default()));
    let a = warm.graph().file("/p/a.js").unwrap();
    assert_eq!(changed, [a]);
    assert_eq!(shown(&warm, "/p/a.js"), ["unchecked "]);
}
