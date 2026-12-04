//! The coverage fact's cost (rev-pr38 c1, c2): which program includes a file is an index lookup
//! per ancestor directory, not a scan of every checking program; the import closure is linear in
//! the graph, not in files × importers through a shared module; and an import edit that cannot
//! move a file into or out of a program does not compute it again. Counted work
//! (`solid_kernel::work`), never timed; before these fixes c1 took 2.7 s and c2 1.2 s (load)
//! and 1.2 s (edit) in a release build.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;
mod support;

use solid_project::{Checks, Project, TypeScope};
use solid_resolve::{NodeResolver, ResolveOptions};
use support::Fixture;

const BAD: &str = "const n = 1; n.foo;\nexport {};\n";

fn load(fixture: &Fixture) -> Project<NodeResolver> {
    let resolver =
        NodeResolver::new(ResolveOptions::default()).with_workspace(vec![fixture.root.clone()]);
    let mut project = Project::with_checks(resolver, Checks::default());
    let sources = fixture.sources();
    project.update_many(sources.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    project
}

/// c1: n checking programs and n JavaScript files outside every one of them: which program
/// includes a file is an index lookup per ancestor directory, so loading the project and asking
/// every file costs linear work (`solid_kernel::work`: each file-system probe, each ancestor
/// and each program asked), never timed. Before the index, 4,000 × 4,000 took 2.6 s in a
/// release build.
#[test]
fn many_checking_programs_are_indexed() {
    scaling::assert_linear(
        "checking programs × loose files",
        250,
        |n| {
            let mut files: Vec<(String, String)> =
                vec![(".git/HEAD".to_owned(), "ref: refs/heads/main\n".to_owned())];
            for index in 0..n {
                files.push((
                    format!("packages/p{index}/tsconfig.json"),
                    r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"] }"#
                        .to_owned(),
                ));
                files.push((format!("loose/d{}/f{index}.js", index % 64), BAD.to_owned()));
            }
            let files: Vec<(&str, &str)> = files
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_str()))
                .collect();
            (Fixture::new(&files), n)
        },
        |(fixture, n)| {
            let project = load(fixture);
            let answered = (0..*n)
                .filter(|index| {
                    project.programs(&fixture.path(&format!("loose/d{}/f{index}.js", index % 64)))
                        == TypeScope::Unknown
                })
                .count();
            assert_eq!(answered, *n);
        },
    );
}

/// rev2-pr38: programs whose `include` share a fixed prefix (`src/ofN*.js`, none matching) are
/// all candidates for every file under it: each file asks at most a bounded number of them, so
/// 300 files under 4,000 such configs cost what they cost under 250 (before: 173 ms against
/// 937 ms in a release build, with a quadratic deduplication). Counted work
/// (`solid_kernel::work`: each ancestor and each program a file asks), never timed.
#[test]
fn overlapping_programs_are_bounded() {
    const FILES: usize = 300;
    let run = |configs: usize| {
        let mut files: Vec<(String, String)> =
            vec![(".git/HEAD".to_owned(), "ref: refs/heads/main\n".to_owned())];
        for index in 0..configs {
            files.push((
                format!("configs/tsconfig.p{index}.json"),
                format!(
                    r#"{{ "compilerOptions": {{ "checkJs": true, "noEmit": true }}, "include": ["../src/of{index}*.js"] }}"#
                ),
            ));
        }
        for index in 0..FILES {
            files.push((format!("src/f{index}.js"), BAD.to_owned()));
        }
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let fixture = Fixture::new(&files);
        let project = load(&fixture);
        let unknown = (0..FILES)
            .filter(|index| {
                project.programs(&fixture.path(&format!("src/f{index}.js"))) == TypeScope::Unknown
            })
            .count();
        assert_eq!(unknown, FILES, "{configs} configs");
        // The per-file answers alone, the configs read by the first.
        let resolver = NodeResolver::new(ResolveOptions::default());
        resolver.set_workspace(vec![fixture.root.clone()]);
        let ask = |index: usize| {
            solid_project::Resolver::js_programs(
                &resolver,
                &fixture.path(&format!("src/f{index}.js")),
            )
        };
        let _ = ask(0);
        solid_kernel::work::counted(|| {
            for index in 1..FILES {
                let _ = ask(index);
            }
        })
        .0
    };
    let few = run(250);
    let many = run(4_000);
    eprintln!("scaling: overlapping programs, 300 files | 250 / 4,000 configs | {few} | {many}");
    // Bounded: the same per file whatever the programs (unbounded, 16 times the work).
    assert!(few > 0, "no work counted");
    assert!(
        many <= few + few / 10,
        "300 files under 4,000 overlapping programs did {many} units, {few} under 250"
    );
}

/// c2: k leaves behind one barrel, imported by k pages, all outside the one checking program;
/// then an import added to a page (it cannot move a file: the page is no program's). Loading
/// is linear in k and an edit's work does not grow with k (computing the closure again did:
/// 17 s in a debug build). Counted work (`solid_kernel::work`), never timed.
#[test]
fn a_shared_barrel_stays_linear() {
    let barrel = |k: usize| {
        let mut files: Vec<(String, String)> = vec![
            (
                "app/tsconfig.json".to_owned(),
                r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"] }"#
                    .to_owned(),
            ),
            ("app/src/main.ts".to_owned(), "export {};\n".to_owned()),
        ];
        let mut barrel = String::new();
        for index in 0..k {
            files.push((
                format!("lib/leaf{index}.js"),
                format!("export const v{index} = 1;\n"),
            ));
            barrel.push_str(&format!("export * from './leaf{index}.js';\n"));
            files.push((
                format!("pages/p{index}.js"),
                "import '../lib/barrel.js';\nexport {};\n".to_owned(),
            ));
        }
        files.push(("lib/barrel.js".to_owned(), barrel));
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        Fixture::new(&files)
    };
    scaling::assert_linear("a shared barrel, loading", 250, barrel, |fixture| {
        let project = load(fixture);
        assert_eq!(
            project.programs(&fixture.path("lib/leaf7.js")),
            TypeScope::Unknown
        );
    });
    // Ten import edits of a page, at k and 4k: the same work.
    let edits = |k: usize| {
        let fixture = barrel(k);
        let mut project = load(&fixture);
        let page = fixture.path("pages/p1.js");
        solid_kernel::work::counted(|| {
            for edit in 0..10 {
                project.update(
                    &page,
                    &format!(
                        "import '../lib/barrel.js';\nimport '../lib/leaf{edit}.js';\nexport {{}};\n"
                    ),
                );
            }
        })
        .0
    };
    let (small, large) = (edits(250), edits(1_000));
    eprintln!("scaling: a shared barrel, ten edits | 250 / 1,000 leaves | {small} | {large}");
    assert!(small > 0, "no work counted");
    assert!(
        large <= small + small / 10,
        "ten import edits: {small} units at 250 leaves, {large} at 1,000"
    );
    // A program's file importing a page brings the page, the barrel and every leaf in.
    let fixture = barrel(250);
    let mut project = load(&fixture);
    let page = fixture.path("pages/p1.js");
    project.update(
        &fixture.path("app/src/main.ts"),
        "import '../../pages/p2.js';\nexport {};\n",
    );
    assert_eq!(
        project.programs(&fixture.path("lib/leaf7.js")),
        TypeScope::Checked
    );
    assert_eq!(project.programs(&page), TypeScope::Unknown);
    // And dropped again, they leave.
    project.update(&fixture.path("app/src/main.ts"), "export {};\n");
    assert_eq!(
        project.programs(&fixture.path("lib/leaf7.js")),
        TypeScope::Unknown
    );
}
