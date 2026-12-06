//! The review bank: the shapes reviews keep finding a rule's report false in ("the reported
//! thing doesn't actually happen"), as transformers a rule's equivalence test applies to its own
//! reporting snippets, with a reach gate and calibration twins so that a passing probe cannot be
//! vacuous. `tests/review_bank.rs` holds the bank's own calibration and the worked example;
//! README.md, "The review bank", says how to add a reproduction.
//!
//! - A [`Snippet`] is a reporting rule test: a module with `@SITE@` where the reported statement
//!   ([`Snippet::site`]) goes, and what stands there when it is gone ([`Snippet::neutral`]).
//! - A [`Shape`] (indexed by its review class, [`Row`]) rewrites the snippet around the site,
//!   in a **dead** form where the site never runs or does nothing (`if (false) { … }`, after
//!   `return;`, inside an uncalled function, under `<Show when={false}>`, its writer element
//!   made `disabled`, …) and a **live** form, the same carrier with the site running (`if
//!   (true) { … }`, `[0].forEach(…)`, `<Show when={true}>`, …). Templates ([`Rewrite`]), so a
//!   shape is data.
//! - [`probes`] makes, for a snippet and the shapes that apply to it, the snippet's
//!   **calibration twin** (the site as written against the neutral: [`Expect::Diff`], the
//!   difference the claim is about, which proves the probe can see one), and per shape the dead
//!   form ([`Expect::Same`]: the site under the shape against the neutral under the same shape)
//!   and the live form ([`Expect::Diff`]: the shape's own twin, which proves the carrier does
//!   not hide the difference, and tells whether a rule follows the carrier at all).
//! - [`run`] runs every probe through the harness (client, SSR, hydratable SSR, hydration) in
//!   the production and the development builds and gives each probe's failures: a difference
//!   where none may be, none where a twin must have one, and the **reach gate**.
//!
//! The reach gate. Every probe module is instrumented: two flags of the module, `__reach_host`
//! (set where the site stood in the snippet, before the shape's code: the code around the site
//! ran) and `__reach_site` (set first in the site's slot, in both variants: the site itself
//! ran), and an export `__reach()` that the runner calls once each run is over and logs (`order
//! log reach host=<0|1> site=<0|1>`: `runner/run.cjs`, `logReach`). A flag is an assignment to
//! a `let` of the module, which the rules prove completes normally; the runner, not the module,
//! reads them: a call of the harness's `log()` before a site makes a rule read the site as
//! maybe unreached (#105's review), and a module-level `onCleanup(…)` call silences
//! `solid/no-write-in-pure-computation` on the whole module. A gated probe ([`Probe::gated`])
//! fails unless, in every run of every scenario its claim applies to ([`Snippet::scenarios`]),
//! on both sides, the line is there with `host=1` and `site=` what the shape says
//! ([`Shape::site_runs`]; the twin's site runs): a silent probe whose code never ran, or whose
//! shape did not do what it says, is caught.
#![cfg(feature = "harness")]

use solid_diff::{Input, InputKind};

use crate::{Backend, Build, CaseInput, CaseResult, Config, run_in};

/// The review classes: each a reason a reported thing does not happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Row {
    S1,
    S2,
    S3,
    S4,
    S5,
    S6,
    S7,
    S8,
    S9,
    S10,
    S11,
    S12,
}

impl Row {
    pub const ALL: [Row; 12] = [
        Row::S1,
        Row::S2,
        Row::S3,
        Row::S4,
        Row::S5,
        Row::S6,
        Row::S7,
        Row::S8,
        Row::S9,
        Row::S10,
        Row::S11,
        Row::S12,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Row::S1 => "dead paths",
            Row::S2 => "abrupt predecessors",
            Row::S3 => "never invoked",
            Row::S4 => "events never delivered",
            Row::S5 => "values that don't change",
            Row::S6 => "output that doesn't differ",
            Row::S7 => "rebuilt by an owner",
            Row::S8 => "closed world on function values",
            Row::S9 => "replaced built-ins",
            Row::S10 => "a TypeScript error elsewhere",
            Row::S11 => "a fix observed after the first render",
            Row::S12 => "validators",
        }
    }
}

/// A scenario of the harness a claim is about (`runner/worker.cjs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    /// The fresh client (`dom`): mount, settle, `tick`, every element clicked, `tick`, dispose.
    Client,
    /// `renderToString` of the `ssr` output.
    Ssr,
    /// `renderToString` of the hydratable `ssr` output.
    SsrHydratable,
    /// The hydratable client hydrating a server's HTML, then the client's steps.
    Hydrate,
}

impl Scenario {
    pub const ALL: &[Scenario] = &[
        Scenario::Client,
        Scenario::Ssr,
        Scenario::SsrHydratable,
        Scenario::Hydrate,
    ];
    /// The client builds' scenarios.
    pub const CLIENT: &[Scenario] = &[Scenario::Client, Scenario::Hydrate];

    /// The scenario of a run of the dump (`client a:dom #1`, `server b:ssrH #6`, `hydrate
    /// a:domH (html given) #7`) and its side (`'a'`, `'b'`).
    fn of_run(name: &str) -> Option<(Scenario, char)> {
        let (kind, rest) = name.split_once(' ')?;
        let (side, rest) = rest.split_once(':')?;
        let mode = rest.split(' ').next()?;
        let scenario = match (kind, mode) {
            ("client", _) => Scenario::Client,
            ("server", "ssr") => Scenario::Ssr,
            ("server", "ssrH") => Scenario::SsrHydratable,
            ("hydrate", _) => Scenario::Hydrate,
            _ => return None,
        };
        Some((scenario, side.chars().next()?))
    }

    /// The scenario of a difference (`client`, `ssr`, `ssr-hydratable`, `hydrate B/B vs A/A`).
    fn of_difference(name: &str) -> Option<Scenario> {
        Some(match name {
            "client" | "client (no props)" => Scenario::Client,
            "ssr" => Scenario::Ssr,
            "ssr-hydratable" => Scenario::SsrHydratable,
            _ if name.starts_with("hydrate ") => Scenario::Hydrate,
            _ => return None,
        })
    }
}

/// Where `@SITE@` stands in a snippet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// A statement of the module's top level.
    Module,
    /// A statement of a function's body (`return;` may precede it).
    Function,
}

/// A reporting rule test, written so the bank can rewrite it around the reported statement.
#[derive(Clone, Copy, Debug)]
pub struct Snippet {
    pub name: &'static str,
    /// The module (TSX), `@SITE@` where the reported statement goes. Imports first, one per
    /// line (the instrumentation goes after them: this compiler wants imports at the top); it
    /// exports what renders (the harness's roots).
    pub source: &'static str,
    /// The reported statement, one statement ending in `;`.
    pub site: &'static str,
    /// What stands where the site was in the variant without it (`""`: nothing).
    pub neutral: &'static str,
    pub at: At,
    /// The JSX element whose rendering runs the site (`<Writer />`), written once in `source`:
    /// the element shapes wrap it.
    pub element: Option<&'static str>,
    /// The start of the opening tag of the element whose event handler runs the site
    /// (`<button`), written once in `source`: the event shapes change it.
    pub writer: Option<&'static str>,
    /// The scenarios the claim is about: where the twin must differ and where the reach gate
    /// reads the markers.
    pub scenarios: &'static [Scenario],
    /// The builds the claim is about: where the twin must differ (every probe runs in both).
    pub builds: &'static [Build],
    /// The probes are held to the reach gate ([`Probe::gated`]; opt-in, for now: off in
    /// [`Snippet::new`]).
    pub gated: bool,
}

impl Snippet {
    /// A snippet with the defaults: the site removed in the neutral variant, the client's
    /// scenarios, both builds, no element or writer, not gated.
    pub const fn new(name: &'static str, source: &'static str, site: &'static str, at: At) -> Self {
        Snippet {
            name,
            source,
            site,
            neutral: "",
            at,
            element: None,
            writer: None,
            scenarios: Scenario::CLIENT,
            builds: &[Build::Production, Build::Development],
            gated: false,
        }
    }

    fn at_site(&self, replacement: &str) -> String {
        assert_eq!(
            self.source.matches("@SITE@").count(),
            1,
            "{}: `@SITE@` once",
            self.name
        );
        self.source.replacen("@SITE@", replacement, 1)
    }
}

/// How a shape rewrites a snippet. In every template `@SLOT@` is what goes where the site stood
/// (`__reach_site = 1; <site or neutral>`) and `@HOST@` the host marker's expression
/// (`__reach_host = 1`), which the template places where the code around the site still runs.
#[derive(Clone, Copy, Debug)]
pub enum Rewrite {
    /// The site's statement replaced by a template (`@HOST@; if (false) { @SLOT@ }`).
    Statement {
        dead: &'static str,
        live: &'static str,
        /// Only where `@SITE@` is in a function's body ([`At::Function`]).
        in_function: bool,
    },
    /// The snippet's [`Snippet::element`] replaced by a template (`@ELEMENT@`), and `import`
    /// added.
    Element {
        dead: &'static str,
        live: &'static str,
        import: &'static str,
    },
    /// The snippet's [`Snippet::writer`] (the start of an opening tag) replaced by a template
    /// (`@WRITER@`).
    Writer {
        dead: &'static str,
        live: &'static str,
    },
    /// The site, a call `f(…);`, made `f((v) => v);` (live: as written).
    IdentityWrite,
}

/// A shape: a rewrite of a snippet around its site, of one review class, in a form where the
/// site never runs or does nothing (`dead`) and the same carrier left live (`live`: the shape's
/// calibration twin).
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// A short name, unique in [`SHAPES`].
    pub id: &'static str,
    pub row: Row,
    /// What the shape writes.
    pub what: &'static str,
    /// Whether the site runs under the dead form (the reach gate's `site=`; the live form's
    /// always runs).
    pub site_runs: bool,
    pub rewrite: Rewrite,
}

const fn statement(
    id: &'static str,
    row: Row,
    what: &'static str,
    dead: &'static str,
    live: &'static str,
) -> Shape {
    Shape {
        id,
        row,
        what,
        site_runs: false,
        rewrite: Rewrite::Statement {
            dead,
            live,
            in_function: false,
        },
    }
}

/// The library, by row. Each entry's runtime behaviour, dead and live, is calibrated by
/// `tests/review_bank.rs`'s `every_shape_is_calibrated`.
pub const SHAPES: &[Shape] = &[
    // ---- S1: dead paths --------------------------------------------------------------------
    statement(
        "if-false",
        Row::S1,
        "`if (false) { site }`",
        "@HOST@; if (false) { @SLOT@ }",
        "@HOST@; if (true) { @SLOT@ }",
    ),
    statement(
        "while-false",
        Row::S1,
        "`while (false) { site }`",
        "@HOST@; while (false) { @SLOT@ }",
        "@HOST@; while (true) { @SLOT@ break; }",
    ),
    statement(
        "and-false",
        Row::S1,
        "`false && (() => { site })();`",
        "@HOST@; false && (() => { @SLOT@ })();",
        "@HOST@; true && (() => { @SLOT@ })();",
    ),
    Shape {
        id: "show-false",
        row: Row::S1,
        what: "the element that runs the site under `<Show when={false}>`",
        site_runs: false,
        // `keyed` (its default, `false`) carries the host marker: `Show` reads it once as it
        // is created, whichever branch it renders (a fragment around it would not compile
        // under an element).
        rewrite: Rewrite::Element {
            dead: "<__BankShow when={false} keyed={(@HOST@, false)}>@ELEMENT@</__BankShow>",
            live: "<__BankShow when={true} keyed={(@HOST@, false)}>@ELEMENT@</__BankShow>",
            import: "import { Show as __BankShow } from \"solid-js\";",
        },
    },
    // ---- S2: abrupt predecessors -------------------------------------------------------------
    Shape {
        id: "after-return",
        row: Row::S2,
        what: "`return; site` (in a function's body)",
        site_runs: false,
        rewrite: Rewrite::Statement {
            dead: "@HOST@; return; @SLOT@",
            live: "@HOST@; @SLOT@",
            in_function: true,
        },
    },
    statement(
        "after-break",
        Row::S2,
        "`__bank: { break __bank; site }`",
        "@HOST@; __bank: { break __bank; @SLOT@ }",
        "@HOST@; __bank: { @SLOT@ }",
    ),
    statement(
        "after-throw",
        Row::S2,
        "`try { throw 0; site } catch {}`",
        "@HOST@; try { throw 0; @SLOT@ } catch {}",
        // A catch that rethrows: what the site throws (the development build's refused
        // write) still shows.
        "@HOST@; try { @SLOT@ } catch (e) { throw e; }",
    ),
    statement(
        "after-throwing-iife",
        Row::S2,
        "`try { (() => { throw 0; })(); site } catch {}`",
        "@HOST@; try { (() => { throw 0; })(); @SLOT@ } catch {}",
        "@HOST@; try { (() => {})(); @SLOT@ } catch (e) { throw e; }",
    ),
    // ---- S3: never invoked -------------------------------------------------------------------
    statement(
        "uncalled-arrow",
        Row::S3,
        "`const __bankNever = () => { site };`, never called",
        "@HOST@; const __bankNever = () => { @SLOT@ };",
        "@HOST@; const __bankNever = () => { @SLOT@ }; __bankNever();",
    ),
    statement(
        "uncalled-function",
        Row::S3,
        "`function __bankNever() { site }`, never called",
        "@HOST@; function __bankNever() { @SLOT@ }",
        "@HOST@; function __bankNever() { @SLOT@ } __bankNever();",
    ),
    statement(
        "empty-foreach",
        Row::S3,
        "`[].forEach(() => { site });`: a callback of an empty array",
        "@HOST@; ([] as number[]).forEach(() => { @SLOT@ });",
        "@HOST@; [0].forEach(() => { @SLOT@ });",
    ),
    // ---- S4: events never delivered ----------------------------------------------------------
    Shape {
        id: "disabled-writer",
        row: Row::S4,
        what: "the writer element `disabled` (Solid's delegated handler skips a disabled node)",
        site_runs: false,
        rewrite: Rewrite::Writer {
            dead: "@WRITER@ disabled data-bank={(@HOST@, \"\")}",
            live: "@WRITER@ data-bank={(@HOST@, \"\")}",
        },
    },
    // ---- S5: values that don't change --------------------------------------------------------
    Shape {
        id: "identity-write",
        row: Row::S5,
        what: "a signal setter's call `set(x)` made `set((v) => v)`: the value it already holds",
        site_runs: true,
        rewrite: Rewrite::IdentityWrite,
    },
    // ---- S8: closed world on function values -------------------------------------------------
    statement(
        "reassigned-before-call",
        Row::S8,
        "the site in a function value replaced before the call: `let f = () => { site }; f = () => {}; f();`",
        "@HOST@; let __bankF = () => { @SLOT@ }; __bankF = () => {}; __bankF();",
        "@HOST@; let __bankF = () => { @SLOT@ }; __bankF();",
    ),
    // ---- S9: replaced built-ins --------------------------------------------------------------
    statement(
        "own-foreach",
        Row::S9,
        "an array whose `forEach` an own property replaces: `xs.forEach = () => {}; xs.forEach(() => { site });`",
        "@HOST@; const __bankXs = [0]; __bankXs.forEach = () => {}; __bankXs.forEach(() => { @SLOT@ });",
        "@HOST@; const __bankXs = [0]; __bankXs.forEach(() => { @SLOT@ });",
    ),
    statement(
        "own-call",
        Row::S9,
        "a function whose `call` an own property replaces: `f.call = () => {}; f.call(null);`",
        "@HOST@; const __bankG = () => { @SLOT@ }; __bankG.call = (() => {}) as any; __bankG.call(null);",
        "@HOST@; const __bankG = () => { @SLOT@ }; __bankG.call(null);",
    ),
];

/// The shape named `id`.
pub fn shape(id: &str) -> &'static Shape {
    SHAPES
        .iter()
        .find(|shape| shape.id == id)
        .unwrap_or_else(|| panic!("no shape {id}"))
}

const SITE_MARK: &str = "__reach_site = 1; ";
const HOST: &str = "__reach_host = 1";

impl Shape {
    /// The module with the shape applied (`live`: its live form) around `slot`; `None` when the
    /// shape does not apply to the snippet.
    pub fn apply(&self, snippet: &Snippet, slot: &str, live: bool) -> Option<String> {
        let pick =
            |dead: &'static str, live_form: &'static str| if live { live_form } else { dead };
        let fill = |template: &str| template.replace("@HOST@", HOST).replace("@SLOT@", slot);
        match self.rewrite {
            Rewrite::Statement {
                dead,
                live: live_form,
                in_function,
            } => {
                if in_function && snippet.at != At::Function {
                    return None;
                }
                Some(snippet.at_site(&fill(pick(dead, live_form))))
            }
            Rewrite::Element {
                dead,
                live: live_form,
                import,
            } => {
                let element = snippet.element?;
                let module = snippet.at_site(slot);
                assert_eq!(
                    module.matches(element).count(),
                    1,
                    "{}: {element}",
                    snippet.name
                );
                let wrapped = fill(pick(dead, live_form)).replace("@ELEMENT@", element);
                Some(format!(
                    "{import}\n{}",
                    module.replacen(element, &wrapped, 1)
                ))
            }
            Rewrite::Writer {
                dead,
                live: live_form,
            } => {
                let writer = snippet.writer?;
                let module = snippet.at_site(slot);
                assert_eq!(
                    module.matches(writer).count(),
                    1,
                    "{}: {writer}",
                    snippet.name
                );
                let opened = fill(pick(dead, live_form)).replace("@WRITER@", writer);
                Some(module.replacen(writer, &opened, 1))
            }
            Rewrite::IdentityWrite => {
                let call = snippet.site.trim().strip_suffix(';')?.trim();
                let open = call.find('(')?;
                let callee = &call[..open];
                if !call.ends_with(')')
                    || callee.is_empty()
                    || !callee
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
                {
                    return None;
                }
                let slot = if live {
                    slot.to_owned()
                } else {
                    slot.replacen(snippet.site, &format!("{callee}((v) => v);"), 1)
                };
                Some(snippet.at_site(&format!("{HOST}; {slot}")))
            }
        }
    }
}

/// What a probe's two variants must show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expect {
    /// No difference in the claim's scenarios ([`Snippet::scenarios`]; a compile difference
    /// counts everywhere), in either build: the site under the shape does nothing the claim is
    /// about. Outside them it may (the development server warns on any signal write, the
    /// value it already holds included: S5 is a client shape).
    Same,
    /// `expect-diff`: a difference in a scenario of the claim, in each build of the claim: the
    /// calibration twin.
    Diff,
}

/// What a probe is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The snippet's calibration twin: the site as written ([`Expect::Diff`]).
    Twin,
    /// The site under a shape's dead form ([`Expect::Same`]).
    Shaped,
    /// The site under the same shape's live form: the shape's calibration twin
    /// ([`Expect::Diff`]). A rule that does not report it does not follow the shape's carrier,
    /// and its silence under the dead form proves nothing about the shape.
    Live,
}

/// One probe: side A with the site, side B with the neutral, under one shape (or none: the
/// twin).
#[derive(Clone, Debug)]
pub struct Probe {
    pub key: String,
    pub snippet: Snippet,
    /// `None`: the snippet's twin.
    pub shape: Option<&'static Shape>,
    pub kind: Kind,
    pub expect: Expect,
    /// Held to the reach gate (from [`Snippet::gated`]; a probe may opt in or out alone).
    pub gated: bool,
    /// The site's slot runs (the reach gate's `site=`).
    pub site_runs: bool,
    pub a: String,
    pub b: String,
}

impl Probe {
    /// The byte range of the site in side A's source (a rule's report on it overlaps it).
    pub fn site_range(&self) -> std::ops::Range<usize> {
        let at = self.a.find(SITE_MARK).expect("the site's marker") + SITE_MARK.len();
        let end = if self.a[at..].starts_with(self.snippet.site) {
            at + self.snippet.site.len()
        } else {
            // Rewritten (`identity-write`): up to its `;`.
            at + self.a[at..].find(';').map_or(0, |end| end + 1)
        };
        at..end
    }

    pub fn row(&self) -> Option<Row> {
        self.shape.map(|shape| shape.row)
    }

    pub fn label(&self) -> String {
        match (self.shape, self.kind) {
            (Some(shape), Kind::Live) => {
                format!("{} {:?} {} (live)", self.snippet.name, shape.row, shape.id)
            }
            (Some(shape), _) => format!("{} {:?} {}", self.snippet.name, shape.row, shape.id),
            (None, _) => format!("{} twin", self.snippet.name),
        }
    }
}

/// The module instrumented: after the snippet's imports, the reach flags and the `__reach`
/// export the runner reads once each run is over (`runner/run.cjs`, `logReach`), before the
/// snippet's code: a module whose site throws while it loads still says how far it got.
pub fn instrument(module: &str) -> String {
    assert!(
        module.contains("export "),
        "a bank snippet exports what renders (a module without exports renders every top-level binding with JSX, and `__reach` would make it one with exports)\n{module}"
    );
    let mut head = 0;
    for line in module.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("import ") || trimmed.is_empty() || trimmed.starts_with("//") {
            head += line.len();
        } else {
            break;
        }
    }
    format!(
        "{}let __reach_host = 0, __reach_site = 0;\nexport const __reach = () => \"host=\" + __reach_host + \" site=\" + __reach_site;\n{}",
        &module[..head],
        &module[head..]
    )
}

/// The probes of `snippet`: its twin first, then for each of `shapes` that applies to it the
/// dead form and the live form.
pub fn probes(snippet: &Snippet, shapes: &[&'static Shape]) -> Vec<Probe> {
    // No claimed scenario or build: nothing a twin must show, nothing the gate reads.
    assert!(
        !snippet.scenarios.is_empty() && !snippet.builds.is_empty(),
        "{}: a claim names its scenarios and builds",
        snippet.name
    );
    let slot = |site: &str| format!("{SITE_MARK}{site}");
    let mut out = vec![Probe {
        key: format!("{}/twin", snippet.name),
        snippet: *snippet,
        shape: None,
        kind: Kind::Twin,
        expect: Expect::Diff,
        gated: snippet.gated,
        site_runs: true,
        a: instrument(&snippet.at_site(&format!("{HOST}; {}", slot(snippet.site)))),
        b: instrument(&snippet.at_site(&format!("{HOST}; {}", slot(snippet.neutral)))),
    }];
    for shape in shapes {
        for live in [false, true] {
            let Some(a) = shape.apply(snippet, &slot(snippet.site), live) else {
                continue;
            };
            let b = shape
                .apply(snippet, &slot(snippet.neutral), live)
                .expect("a shape that applies to the site applies to the neutral");
            out.push(Probe {
                key: format!(
                    "{}/{}{}",
                    snippet.name,
                    shape.id,
                    if live { "-live" } else { "" }
                ),
                snippet: *snippet,
                shape: Some(shape),
                kind: if live { Kind::Live } else { Kind::Shaped },
                expect: if live { Expect::Diff } else { Expect::Same },
                gated: snippet.gated,
                site_runs: live || shape.site_runs,
                a: instrument(&a),
                b: instrument(&b),
            });
        }
    }
    out
}

/// The probe as one harness case: A against B.
pub fn case(probe: &Probe) -> CaseInput {
    let input = |source: &str| Input {
        path: format!("review-bank/{}.tsx", probe.key).into(),
        filename: "probe.tsx".to_owned(),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    };
    let mut case = CaseInput::single(input(&probe.a));
    case.variants = Some([[None, None], [Some(input(&probe.b)), None]]);
    case
}

/// The builds every probe runs in, with this compiler's matching option.
pub const BUILDS: [(Build, &str); 2] = [
    (Build::Production, "ours"),
    (Build::Development, "ours+dev=true"),
];

/// Runs `probes` in both builds; each probe's failures (empty: it holds).
pub fn run(probes: &[Probe], threads: usize) -> Vec<Vec<String>> {
    let mut failures = vec![Vec::new(); probes.len()];
    let cases: Vec<CaseInput> = probes.iter().map(case).collect();
    for (build, spec) in BUILDS {
        let backend = Backend::parse(spec).expect("a backend");
        let config = Config {
            a: &backend,
            b: &backend,
            threads,
            save_a: None,
            normalize_keys: false,
            fix_check: None,
            dump: true,
            progress: false,
        };
        let results = run_in(&cases, &config, build);
        for ((probe, result), failures) in probes.iter().zip(&results).zip(&mut failures) {
            for failure in judge(probe, build, result) {
                failures.push(format!("{} ({build:?}): {failure}", probe.label()));
            }
        }
    }
    failures
}

/// What `result` (one build's run of `probe`) fails of the probe's expectations.
pub fn judge(probe: &Probe, build: Build, result: &CaseResult) -> Vec<String> {
    let mut failures = Vec::new();
    if let Some(crash) = &result.crash {
        failures.push(format!("crashed: {crash}"));
        return failures;
    }
    // Both sides failing to compile a mode compare equal and run nothing there.
    for note in &result.notes {
        if note.ends_with("both sides fail to compile") {
            failures.push(format!("{note}: nothing ran"));
        }
    }
    match probe.expect {
        Expect::Same => {
            let claimed: Vec<crate::Difference> = result
                .differences
                .iter()
                .filter(|difference| {
                    Scenario::of_difference(&difference.scenario)
                        .is_none_or(|scenario| probe.snippet.scenarios.contains(&scenario))
                })
                .cloned()
                .collect();
            if !claimed.is_empty() {
                failures.push(format!(
                    "expected no difference, got {}",
                    describe(&claimed)
                ));
            }
        }
        Expect::Diff => {
            let claimed = result.differences.iter().any(|difference| {
                Scenario::of_difference(&difference.scenario)
                    .is_some_and(|scenario| probe.snippet.scenarios.contains(&scenario))
            });
            if probe.snippet.builds.contains(&build) && !claimed {
                failures.push(format!(
                    "expect-diff: no difference in {:?} (got {})",
                    probe.snippet.scenarios,
                    describe(&result.differences)
                ));
            }
        }
    }
    if probe.gated {
        failures.extend(reach_failures(probe, result));
    }
    failures
}

fn describe(differences: &[crate::Difference]) -> String {
    if differences.is_empty() {
        return "none".to_owned();
    }
    differences
        .iter()
        .map(|d| format!("[{} {}: {:?} / {:?}]", d.scenario, d.category, d.a, d.b))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The reach gate: in every run of the claim's scenarios, on both sides, `host=1` and `site=`
/// what the probe says.
pub fn reach_failures(probe: &Probe, result: &CaseResult) -> Vec<String> {
    let mut failures = Vec::new();
    let Some(logs) = result.logs.as_ref().and_then(|logs| logs.as_object()) else {
        return vec!["reach gate: no logs (run with `dump`)".to_owned()];
    };
    let want_site = if probe.site_runs { "1" } else { "0" };
    for &scenario in probe.snippet.scenarios {
        for side in ['a', 'b'] {
            let runs: Vec<_> = logs
                .iter()
                .filter(|(name, _)| Scenario::of_run(name) == Some((scenario, side)))
                .collect();
            if runs.is_empty() {
                failures.push(format!("reach gate: {scenario:?} never ran on side {side}"));
            }
            for (name, entries) in runs {
                let line = entries
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry.as_str())
                    .find_map(|entry| entry.strip_prefix("order log reach "));
                match line.and_then(|line| line.split_once(' ')) {
                    None => failures.push(format!(
                        "reach gate: `{name}` never logged its markers (the module never loaded or its owner was never disposed)"
                    )),
                    Some((host, site)) => {
                        if host != "host=1" {
                            failures.push(format!(
                                "reach gate: `{name}`: the site's position never ran ({host})"
                            ));
                        }
                        if site.strip_prefix("site=") != Some(want_site) {
                            failures.push(format!(
                                "reach gate: `{name}`: {site}, the probe says site={want_site}"
                            ));
                        }
                    }
                }
            }
        }
    }
    failures
}

/// The per-row table of `probes`: the library's shapes, the dead-form probes, the live twins,
/// and the reach-gated probes, every row included (zeros too).
pub fn counts(probes: &[Probe]) -> String {
    let mut out = String::from("row | class | shapes | dead | live twins | reach-gated\n");
    for row in Row::ALL {
        let shapes = SHAPES.iter().filter(|shape| shape.row == row).count();
        let of_row = || probes.iter().filter(move |probe| probe.row() == Some(row));
        out.push_str(&format!(
            "{row:?} | {} | {shapes} | {} | {} | {}\n",
            row.title(),
            of_row().filter(|probe| probe.kind == Kind::Shaped).count(),
            of_row().filter(|probe| probe.kind == Kind::Live).count(),
            of_row().filter(|probe| probe.gated).count(),
        ));
    }
    let twins = || probes.iter().filter(|probe| probe.kind == Kind::Twin);
    out.push_str(&format!(
        "snippet twins | | | | {} | {}\n",
        twins().count(),
        twins().filter(|probe| probe.gated).count()
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SNIPPET: Snippet = Snippet {
        element: Some("<Writer />"),
        writer: Some("<button"),
        gated: true,
        ..Snippet::new(
            "unit",
            "import { createSignal } from \"solid-js\";\nconst [n, setN] = createSignal(0);\nconst Writer = () => { setTimeout(() => { @SITE@ }); return <button onClick={() => {}}>w</button>; };\nexport const App = () => <p>{n()}<Writer /></p>;\n",
            "setN(1);",
            At::Function,
        )
    };

    #[test]
    fn every_shape_applies_to_a_snippet_with_every_hook() {
        let probes = probes(&SNIPPET, &SHAPES.iter().collect::<Vec<_>>());
        assert_eq!(probes.len(), 2 * SHAPES.len() + 1);
        for probe in &probes {
            let rewritten =
                probe.kind == Kind::Shaped && probe.shape.is_some_and(|s| s.id == "identity-write");
            // The site in A and not in B, its marker once; both instrumented after the imports.
            assert_eq!(
                probe.a.matches("setN(1)").count(),
                usize::from(!rewritten),
                "{}",
                probe.a
            );
            assert!(!probe.b.contains("setN(1)"), "{}", probe.b);
            assert_eq!(probe.a.matches(SITE_MARK).count(), 1);
            assert_eq!(probe.b.matches(SITE_MARK).count(), 1);
            assert!(probe.a.contains("__reach_host = 1"));
            let range = probe.site_range();
            assert!(
                probe.a[range.clone()].starts_with("setN("),
                "{}",
                probe.label()
            );
            assert!(probe.a[range].ends_with(';'), "{}", probe.label());
            let lets = probe.a.find("let __reach_host").unwrap();
            assert!(
                probe.a[lets..]
                    .lines()
                    .all(|line| !line.starts_with("import "))
            );
            assert_eq!(probe.expect == Expect::Diff, probe.kind != Kind::Shaped);
        }
        // A live form is not its dead form.
        for pair in probes[1..].chunks(2) {
            assert_ne!(pair[0].a, pair[1].a, "{}", pair[0].label());
        }
    }

    #[test]
    fn shapes_that_need_a_hook_do_not_apply_without_it() {
        let bare = Snippet::new(
            "bare",
            "export const App = () => { @SITE@ return null; };",
            "x();",
            At::Module,
        );
        let ids: Vec<_> = probes(&bare, &SHAPES.iter().collect::<Vec<_>>())
            .iter()
            .filter_map(|probe| probe.shape.map(|shape| shape.id))
            .collect();
        for absent in ["show-false", "disabled-writer", "after-return"] {
            assert!(!ids.contains(&absent), "{absent}");
        }
        assert!(ids.contains(&"identity-write"));
    }

    #[test]
    fn runs_and_differences_map_to_scenarios() {
        assert_eq!(
            Scenario::of_run("client a:dom #1"),
            Some((Scenario::Client, 'a'))
        );
        assert_eq!(
            Scenario::of_run("server b:ssrH #6"),
            Some((Scenario::SsrHydratable, 'b'))
        );
        assert_eq!(
            Scenario::of_run("server a:ssr #3"),
            Some((Scenario::Ssr, 'a'))
        );
        assert_eq!(
            Scenario::of_run("hydrate a:domH (html given) #7"),
            Some((Scenario::Hydrate, 'a'))
        );
        assert_eq!(
            Scenario::of_difference("hydrate A→B vs A/A"),
            Some(Scenario::Hydrate)
        );
        assert_eq!(Scenario::of_difference("compile dom"), None);
    }

    #[test]
    fn every_row_is_counted() {
        let table = counts(&[]);
        for row in Row::ALL {
            assert!(table.contains(&format!("{row:?} | ")), "{table}");
        }
    }
}
