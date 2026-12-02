//! The coverage fact's cost (rev-pr38 c1, c2): which program includes a file is an index lookup
//! per ancestor directory, not a scan of every checking program; the import closure is linear in
//! the graph, not in files × importers through a shared module; and an import edit that cannot
//! move a file into or out of a program does not compute it again. Generous bounds (a debug
//! build); before these fixes c1 took 2.7 s and c2 1.2 s (load) and 1.2 s (edit) in a release
//! build.

mod support;

use std::time::{Duration, Instant};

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

/// c1: 4,000 checking programs and 4,000 JavaScript files outside every one of them, against
/// the same layout whose configs check nothing (where no program is asked): the programs add
/// about nothing. Before the index they added 2.6 s in a release build (18 ms against 2.66 s).
#[test]
fn many_checking_programs_are_indexed() {
    const N: usize = 4_000;
    let run = |check_js: bool| {
        let mut files: Vec<(String, String)> =
            vec![(".git/HEAD".to_owned(), "ref: refs/heads/main\n".to_owned())];
        for index in 0..N {
            files.push((
                format!("packages/p{index}/tsconfig.json"),
                format!(
                    r#"{{ "compilerOptions": {{ "checkJs": {check_js}, "noEmit": true }}, "include": ["src"] }}"#
                ),
            ));
            files.push((format!("loose/d{}/f{index}.js", index % 64), BAD.to_owned()));
        }
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let fixture = Fixture::new(&files);
        let started = Instant::now();
        let project = load(&fixture);
        let expected = if check_js {
            TypeScope::Unknown
        } else {
            TypeScope::Unchecked
        };
        let answered = (0..N)
            .filter(|index| {
                project.programs(&fixture.path(&format!("loose/d{}/f{index}.js", index % 64)))
                    == expected
            })
            .count();
        let elapsed = started.elapsed();
        assert_eq!(answered, N, "checkJs: {check_js}");
        elapsed
    };
    let baseline = run(false);
    let checking = run(true);
    assert!(
        checking < baseline * 2 + Duration::from_millis(500),
        "{N} checking programs × {N} files took {checking:?}, {baseline:?} without checkJs"
    );
}

/// rev2-pr38: programs whose `include` share a fixed prefix (`src/ofN*.js`, none matching) are
/// all candidates for every file under it: each file asks at most a bounded number of them, so
/// 4,000 such configs cost about what 250 do (before: 173 ms against 937 ms in a release build,
/// with a quadratic deduplication).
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
        let started = Instant::now();
        for index in 1..FILES {
            let _ = ask(index);
        }
        started.elapsed()
    };
    let few = run(250);
    let many = run(4_000);
    // Bounded: about the same per file whatever the programs (unbounded, 16 times the work,
    // and the deduplication quadratic).
    assert!(
        many < few * 4 + Duration::from_millis(50),
        "300 files under 4,000 overlapping programs took {many:?}, {few:?} under 250"
    );
}

/// c2: k leaves behind one barrel, imported by k pages, all outside the one checking program;
/// then an import added to a page (it cannot move a file: the page is no program's).
#[test]
fn a_shared_barrel_stays_linear() {
    const K: usize = 4_000;
    let mut files: Vec<(String, String)> = vec![
        (
            "app/tsconfig.json".to_owned(),
            r#"{ "compilerOptions": { "checkJs": true, "noEmit": true }, "include": ["src"] }"#
                .to_owned(),
        ),
        ("app/src/main.ts".to_owned(), "export {};\n".to_owned()),
    ];
    let mut barrel = String::new();
    for index in 0..K {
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
    let fixture = Fixture::new(&files);
    let started = Instant::now();
    let mut project = load(&fixture);
    let loaded = started.elapsed();
    assert_eq!(
        project.programs(&fixture.path("lib/leaf7.js")),
        TypeScope::Unknown
    );
    let page = fixture.path("pages/p1.js");
    let started = Instant::now();
    for edit in 0..10 {
        project.update(
            &page,
            &format!("import '../lib/barrel.js';\nimport '../lib/leaf{edit}.js';\nexport {{}};\n"),
        );
    }
    let edits = started.elapsed() / 10;
    // Linear: 0.8 s in a debug build; quadratic, 17 s.
    assert!(
        loaded < Duration::from_secs(6),
        "{K} leaves behind a barrel: loading took {loaded:?}"
    );
    // 0.3 ms in a debug build; computing the closure again, 17 s.
    assert!(
        edits < Duration::from_millis(200),
        "an import edit took {edits:?}"
    );
    // A program's file importing a page brings the page, the barrel and every leaf in.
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
