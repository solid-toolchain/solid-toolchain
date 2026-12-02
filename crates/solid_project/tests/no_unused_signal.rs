//! `solid/no-unused-signal` in the project host: a half that leaves its module (exported by
//! name, re-exported, read through a namespace) is used there, whatever other modules do with
//! it; the case TypeScript reports unused (TS6133) is left to it in a file it checks, and in
//! JavaScript with no pragma settled by the host from its resolver's coverage answer
//! (`Resolver::js_programs`; no type layer asked), following a configuration change and the
//! cache.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use solid_project::{Checks, JsPrograms, Lookup, Project, RelativeResolver, Resolution, Resolver};

const RULE: &str = "solid/no-unused-signal";

/// `RelativeResolver` whose programs check JavaScript or not, as the test sets.
#[derive(Default)]
struct Config {
    checks_js: AtomicBool,
}

impl Resolver for Config {
    fn resolve(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
        RelativeResolver::default().resolve(importer, specifier, files)
    }

    fn js_programs(&self, _: &str) -> JsPrograms {
        if self.checks_js.load(Ordering::Relaxed) {
            JsPrograms::Checked
        } else {
            JsPrograms::Unchecked
        }
    }
}

fn reported<R: Resolver>(project: &Project<R>, path: &str) -> Vec<String> {
    let file = project.graph().file(path).unwrap();
    let text = project.text(file).unwrap();
    project
        .diagnostics(file)
        .iter()
        .filter(|diagnostic| diagnostic.code == RULE)
        .map(|diagnostic| {
            text[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
        })
        .collect()
}

#[test]
fn halves_that_leave_the_module() {
    let files = [
        // The setter exported by name, written in another module.
        (
            "/src/theme.ts",
            "import { createSignal } from 'solid-js';
const [theme, setTheme] = createSignal('light');
export { setTheme };
export const current = () => theme();
",
        ),
        (
            "/src/toggle.ts",
            "import { setTheme } from './theme';\nsetTheme('dark');\n",
        ),
        // The getter exported, the setter never referenced: nothing anywhere can write it (in
        // JavaScript TypeScript does not check: in a TypeScript file it is TS6133).
        (
            "/src/count.js",
            "import { createSignal } from 'solid-js';
const [count, setCount] = createSignal(0);
export { count };
",
        ),
        (
            "/src/show.ts",
            "import { count } from './count.js';\nconsole.log(count());\n",
        ),
        // Re-exported through a barrel and read through a namespace.
        (
            "/src/state.ts",
            "import { createSignal } from 'solid-js';
const [, setOpen] = createSignal(false);
export { setOpen as setMenuOpen };
",
        ),
        ("/src/index.ts", "export * from './state';\n"),
        (
            "/src/menu.ts",
            "import * as state from './index';\nexport const close = () => state.setMenuOpen(false);\n",
        ),
        // Declared exported: another module may read or write it.
        (
            "/src/shared.ts",
            "import { createSignal } from 'solid-js';\nexport const [flag, setFlag] = createSignal(false);\n",
        ),
    ];
    let mut project = Project::with_checks(Config::default(), Checks::default());
    project.update_many(files);
    assert!(reported(&project, "/src/theme.ts").is_empty());
    assert_eq!(reported(&project, "/src/count.js"), ["setCount"]);
    assert!(reported(&project, "/src/state.ts").is_empty());
    assert!(reported(&project, "/src/shared.ts").is_empty());
    // An importer's edit changes nothing in the module that declares the signal.
    let update = project.update("/src/toggle.ts", "export {};\n");
    let theme = project.graph().file("/src/theme.ts").unwrap();
    assert!(!update.dirty.contains(theme));
    assert!(reported(&project, "/src/theme.ts").is_empty());
}

#[test]
fn check_js_from_the_resolver() {
    let view = "import { createSignal } from 'solid-js';
export function V() {
  const [a, setA] = createSignal(0);
  const [b] = createSignal(1);
  return <p>{a()}{b()}</p>;
}
";
    let store = Arc::new(solid_project::cache::MemoryStore::new());
    let mut project = Project::with_checks(Config::default(), Checks::default());
    project.set_store(Some(store.clone()));
    project.update_many([("/src/v.tsx", view), ("/src/w.jsx", view)]);
    // TypeScript checks the TypeScript file: `setA` is its TS6133.
    assert_eq!(reported(&project, "/src/v.tsx"), ["[b]"]);
    // Not the JavaScript one without `checkJs`.
    assert_eq!(reported(&project, "/src/w.jsx"), ["setA", "[b]"]);
    assert!(!project.wants_types());
    assert_eq!(project.type_plan().questions(), 0);
    // `checkJs` on: TypeScript's there too.
    project
        .graph()
        .resolver()
        .checks_js
        .store(true, Ordering::Relaxed);
    let update = project.invalidate(&["/tsconfig.json"]);
    let w = project.graph().file("/src/w.jsx").unwrap();
    assert!(update.dirty.contains(w));
    assert_eq!(reported(&project, "/src/w.jsx"), ["[b]"]);
    assert!(!project.wants_types());
    // An edit keeps the answer.
    let edited = view.replace("{b()}", "{b()}{1}");
    project.update("/src/w.jsx", &edited);
    assert_eq!(reported(&project, "/src/w.jsx"), ["[b]"]);
    // A fresh project from the cache, under each setting.
    for on in [false, true] {
        let config = Config::default();
        config.checks_js.store(on, Ordering::Relaxed);
        let mut fresh = Project::with_checks(config, Checks::default());
        fresh.set_store(Some(store.clone()));
        fresh.update_many([("/src/w.jsx", view)]);
        let expected: &[&str] = if on { &["[b]"] } else { &["setA", "[b]"] };
        assert_eq!(reported(&fresh, "/src/w.jsx"), expected);
    }
}
