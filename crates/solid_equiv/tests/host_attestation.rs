//! The host render configuration a project host reads off a Vite config
//! (`solid_project::builds::compile`, H1) against what Solid's Vite plugin does with that config:
//! each config is loaded by Vite 8 itself (`createServer` with the file as its `configFile`), and
//! a module is transformed in the client and the SSR environments by `@solidjs/vite-plugin`
//! 3.0.1 (the release this repository's plugin forks, with the same `getSolidOptions` and
//! server-function pass), then rendered on the server. Every option the reader says is known
//! must be what the plugin compiled with:
//!
//! - `hydratable`: the client output claims server markup (`getNextElement`) and the server's
//!   HTML carries hydration keys (`_hk=`) exactly when it is `true`;
//! - `generate`: `web` is a DOM client (`template(`) and a server compile (`ssr(`, no
//!   `template(`); `dom` is the DOM's in both environments;
//! - `effectWrapper`: the client binds a dynamic attribute in an effect (`effect(`) exactly when
//!   it is `true` (absent: the compiler's default, `true`); a computed `false` is left unknown,
//!   and the plugin then compiles no effect, which a default `true` would contradict;
//! - the server-function pass: a `use server` function under `src/` becomes a client reference
//!   (`createServerReference`), one outside `src/` is left as written, and one capturing an
//!   enclosing binding fails the compile in both environments;
//! - the reports the web output modes enable, in both builds: `draggable` as written, React's
//!   `className` as the attribute `classname`, a removed 1.x form a compile error, and
//!   `<mesh onclick={f}>`'s function written as an attribute;
//! - a test runner's compile (Vite's `mode: "test"`, Vitest's): the client claims server markup
//!   exactly as the runner's `hydratable` says where it is known;
//! - `staticMarker` and `builtIns` (W4, M13): the `solid` object's literals, else the compiler's
//!   defaults, which the plugin passes through untouched: only the attested marker writes a
//!   value once (`/*@static*/` by default, `/*@once*/` under `staticMarker: '@once'`), and an
//!   unbound `<Show>` is Solid's exactly when the attested list names it;
//! - `property_reads_kept` (W5, M13): a production build (`vite build`) of a module reading
//!   `null.x` keeps the read wherever the reader says `true`, and drops it under each option
//!   the text check names ([`OPTIMIZER`]).
//!
//! And where the reader proves nothing, the plugin compiles otherwise than a reading of the
//! options it does read would say ([`REFUSED`]; and a config other than the root's
//! `vite.config.*` loaded, as `vite --config` and Vitest do, where `root_compile` refuses).
#![cfg(feature = "harness")]

use std::path::{Path, PathBuf};

use solid_project::builds::compile::{compile, root_compile, server_functions_hold};
use solid_semantic::host::{Known, OutputMode};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The installed package `name` at a version starting `version` (`pnpm install`'s store).
fn package(name: &str, version: &str) -> PathBuf {
    let store = workspace().join("node_modules/.pnpm");
    let prefix = format!("{}@{version}", name.replace('/', "+"));
    let entry = std::fs::read_dir(&store)
        .expect("pnpm install")
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        .unwrap_or_else(|| panic!("{prefix} in {}", store.display()));
    std::fs::canonicalize(entry.path().join("node_modules").join(name)).unwrap()
}

/// What the plugin did with one config.
#[derive(Debug)]
struct Seen {
    /// The client output claims server markup.
    client_hydrates: bool,
    /// The client output is the DOM's (`template(`).
    client_dom: bool,
    /// The client binds the dynamic attribute in an effect.
    client_effect: bool,
    /// The SSR environment's output is the server's (`ssr(`, no `template(`).
    ssr_server: bool,
    /// The server-rendered HTML, `None` when the SSR output does not render on the server.
    html: Option<String>,
    /// The client's template writes React's `className` as the attribute `classname` (any
    /// case), not `class`.
    client_classname: bool,
    /// Whether each removed form's module failed to compile, in the client then the SSR
    /// environment.
    refused: Vec<bool>,
    /// The client writes `<mesh onclick={f}>`'s function as the attribute `onclick`.
    mesh_attribute: bool,
    /// Whether a server function capturing an enclosing binding failed to compile, in the
    /// client then the SSR environment.
    capture: Vec<bool>,
    /// The `use server` module under `src/` became a client reference.
    src_extracted: bool,
    /// The same module outside `src/` did.
    lib_extracted: bool,
    /// The client claims server markup in a test runner's compile (`mode: "test"`).
    test_hydrates: bool,
    /// `title={/*@static*/ props.t}` is written once, outside any effect.
    marked_once: bool,
    /// `data-once={/*@once*/ props.t}` is written once, outside any effect.
    once_once: bool,
    /// An unbound `<Show>` is Solid's (imported or lowered), not a reference to a free `Show`.
    show_built_in: bool,
}

impl Seen {
    fn of(value: &serde_json::Value) -> Seen {
        let flag = |name: &str| value[name].as_bool().expect(name);
        Seen {
            client_hydrates: flag("client_hydrates"),
            client_dom: flag("client_dom"),
            client_effect: flag("client_effect"),
            ssr_server: flag("ssr_server"),
            html: value["html"].as_str().map(str::to_owned),
            client_classname: flag("client_classname"),
            refused: value["refused"]
                .as_array()
                .expect("refused")
                .iter()
                .map(|refused| refused.as_bool().expect("a flag"))
                .collect(),
            mesh_attribute: flag("mesh_attribute"),
            capture: value["capture"]
                .as_array()
                .expect("capture")
                .iter()
                .map(|refused| refused.as_bool().expect("a flag"))
                .collect(),
            src_extracted: flag("src_extracted"),
            lib_extracted: flag("lib_extracted"),
            test_hydrates: flag("test_hydrates"),
            marked_once: flag("marked_once"),
            once_once: flag("once_once"),
            show_built_in: flag("show_built_in"),
        }
    }
}

const CONFIGS: [&str; 17] = [
    "solid()",
    "solid({ start: true })",
    "solid({ start: true, ssr: true, solid: { hydratable: true } })",
    "solid({ ssr: true })",
    "solid({ ssr: false, solid: { hydratable: true } })",
    "solid({ ssr: true, solid: { hydratable: false } })",
    "solid({ solid: { effectWrapper: false } })",
    "solid({ solid: { effectWrapper: true }, ssr: true })",
    // Not a boolean literal (B1: a value read from JSON or `loadEnv`, here `false` computed):
    // left unknown, and the compiler binds nothing in an effect, so the default (`true`) must
    // not stand in for it. (`null` too: the babel compiler writes a plain `className`, the
    // native one, this install's, refuses the option.)
    "solid({ solid: { effectWrapper: !1 } })",
    "solid({ solid: { generate: 'dom' } })",
    "solid({ serverFunctions: true })",
    "solid({ serverFunctions: { directive: 'use server' }, ssr: true })",
    // M13: the marker and built-ins as written; a marker built at run time stays unknown (here
    // it is `@once`, which the default would contradict).
    "solid({ solid: { staticMarker: '@once' } })",
    "solid({ ssr: true, solid: { staticMarker: `@once`, builtIns: ['For'] } })",
    "solid({ solid: { builtIns: [] } })",
    "solid({ solid: { builtIns: ['Show', 'For'] } })",
    "solid({ solid: { staticMarker: '@' + 'once' } })",
];

/// Options the reader refuses, each with what a reading of only the options it does read
/// would say, which the plugin's compile contradicts: `(plugin, solid's compiler compiles the
/// page, the client hydrates)`.
const REFUSED: [(&str, bool, bool); 2] = [
    // A compiler option not read (B1): Solid's compiler skips a module with no
    // `@jsxImportSource solid-js` pragma, and Vite compiles it as React's.
    (
        "solid({ solid: { requireImportSource: 'solid-js' } })",
        true,
        false,
    ),
    // Inherited options (B2): the plugin reads `ssr` through the prototype.
    ("solid({ __proto__: { ssr: true } })", true, false),
];

const PAGE: &str = "export default function Page(props) { return <div draggable class={props.c}>Hello {props.name}<p className=\"r\" /></div>; }\n";

/// A static marker, a comment that is not one, and an unbound built-in tag (W4).
const MARKER: &str = "export default function M(props) { return <div title={/*@static*/ props.t} data-once={/*@once*/ props.t}><Show when={props.w}>y</Show></div>; }\n";

/// A project at `dir` with the packages linked and the page written.
fn project(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir.join("node_modules/@solidjs")).unwrap();
    // A repository's root (`root_compile` reads only one).
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(dir.join("package.json"), "{ \"type\": \"module\" }\n").unwrap();
    for (name, version) in [
        ("@solidjs/vite-plugin", "3.0.1"),
        ("solid-js", "2.0.4"),
        ("@solidjs/web", "2.0.4"),
        ("vite", "8."),
    ] {
        std::os::unix::fs::symlink(package(name, version), dir.join("node_modules").join(name))
            .unwrap();
    }
    std::fs::write(dir.join("src/Page.jsx"), PAGE).unwrap();
    std::fs::write(dir.join("src/Marker.jsx"), MARKER).unwrap();
    // Start mode's app root.
    std::fs::write(
        dir.join("src/App.jsx"),
        "export default function App() { return <main />; }\n",
    )
    .unwrap();
}

/// A config of Solid's plugin called as `plugin`.
fn config(plugin: &str) -> String {
    format!(
        "import solid from '@solidjs/vite-plugin';\nexport default {{ plugins: [{plugin}] }};\n"
    )
}

/// Runs `script` with Node in `dir`, and reads the JSON it prints last.
fn node(dir: &Path, script: &str) -> Vec<serde_json::Value> {
    let runner = dir.join("probe.mjs");
    std::fs::write(&runner, script).unwrap();
    let output = std::process::Command::new("node")
        .arg(&runner)
        .current_dir(dir)
        .output()
        .expect("node");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_str(stdout.lines().last().unwrap_or_default()).expect("the probe's JSON")
}

/// A script printing, for each `(config file, mode)`, whether Solid's compiler compiled the
/// page for the client (`solid`) and whether the client claims server markup (`hydrates`).
fn light(dir: &Path, jobs: &[(PathBuf, &str)]) -> String {
    let jobs = serde_json::to_string(
        &jobs
            .iter()
            .map(|(path, mode)| (path.display().to_string(), *mode))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    format!(
        r#"import {{ createServer }} from "vite";
const out = [];
for (const [configFile, mode] of {jobs}) {{
  const server = await createServer({{
    root: {root:?}, configFile, mode, logLevel: "silent", appType: "custom",
    server: {{ middlewareMode: true, hmr: false, watch: null }},
    optimizeDeps: {{ noDiscovery: true, include: [] }},
  }});
  try {{
    let client = null;
    try {{
      client = (await server.environments.client.transformRequest("/src/Page.jsx")).code;
    }} catch {{}}
    out.push({{
      solid: client !== null && client.includes("template("),
      hydrates: client !== null && client.includes("getNextElement"),
    }});
  }} finally {{
    await server.close();
  }}
}}
console.log(JSON.stringify(out));
"#,
        root = dir.display().to_string(),
    )
}

/// What the light probe saw: `(solid, hydrates)`.
fn lightly(value: &serde_json::Value) -> (bool, bool) {
    (
        value["solid"].as_bool().expect("solid"),
        value["hydrates"].as_bool().expect("hydrates"),
    )
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_attested_options_are_the_plugin_s() {
    let dir = std::env::temp_dir().join(format!("solid-equiv-host-{}", std::process::id()));
    project(&dir);
    // The removed 1.x forms `solid/removed-api` reports (its JSX half).
    for (index, element) in [
        "<div classList={{ a: true }} />",
        "<button on:click={() => 1}>x</button>",
        "<input attr:x=\"1\" />",
    ]
    .iter()
    .enumerate()
    {
        std::fs::write(
            dir.join(format!("src/Removed{index}.jsx")),
            format!("export default () => {element};\n"),
        )
        .unwrap();
    }
    // `solid/event-handlers`: a lower-case `on…` on an element no HTML names, and
    // `solid/no-invalid-server-capture`: a server function capturing an enclosing binding.
    std::fs::write(
        dir.join("src/Mesh.jsx"),
        "export default () => <mesh onclick={() => 1} />;\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/capture.js"),
        "export function outer() { const secret = 1; return async () => { 'use server'; return secret; }; }\n",
    )
    .unwrap();
    let functions = "export async function save(x) { 'use server'; return x + 1; }\n";
    std::fs::write(dir.join("src/fns.js"), functions).unwrap();
    std::fs::write(dir.join("lib/fns.js"), functions).unwrap();
    let mut configs = Vec::new();
    for (index, plugin) in CONFIGS.iter().enumerate() {
        let path = dir.join(format!("vite.config.{index}.js"));
        let text = config(plugin);
        std::fs::write(&path, &text).unwrap();
        configs.push((path, text));
    }
    let script = format!(
        r#"import {{ createServer }} from "vite";
const out = [];
for (const configFile of {configs}) {{
  const server = await createServer({{
    root: {root:?}, configFile, logLevel: "silent", appType: "custom",
    server: {{ middlewareMode: true, hmr: false, watch: null }},
    optimizeDeps: {{ noDiscovery: true, include: [] }},
  }});
  try {{
    const client = (await server.environments.client.transformRequest("/src/Page.jsx")).code;
    const ssr = (await server.environments.ssr.transformRequest("/src/Page.jsx")).code;
    let html = null;
    try {{
      const {{ renderToString }} = await server.ssrLoadModule("@solidjs/web");
      const {{ default: Page }} = await server.ssrLoadModule("/src/Page.jsx");
      html = renderToString(() => Page({{ name: "x", c: "k" }}));
    }} catch {{}}
    const refused = [];
    for (const index of [0, 1, 2]) {{
      for (const environment of [server.environments.client, server.environments.ssr]) {{
        try {{
          await environment.transformRequest(`/src/Removed${{index}}.jsx`);
          refused.push(false);
        }} catch {{
          refused.push(true);
        }}
      }}
    }}
    const mesh = (await server.environments.client.transformRequest("/src/Mesh.jsx")).code;
    const capture = [];
    for (const environment of [server.environments.client, server.environments.ssr]) {{
      try {{
        await environment.transformRequest("/src/capture.js");
        capture.push(false);
      }} catch {{
        capture.push(true);
      }}
    }}
    const marker = (await server.environments.client.transformRequest("/src/Marker.jsx")).code;
    const src = (await server.environments.client.transformRequest("/src/fns.js")).code;
    const lib = (await server.environments.client.transformRequest("/lib/fns.js")).code;
    // A test runner's compile of the same config (Vitest's `mode`).
    const tester = await createServer({{
      root: {root:?}, configFile, mode: "test", logLevel: "silent", appType: "custom",
      server: {{ middlewareMode: true, hmr: false, watch: null }},
      optimizeDeps: {{ noDiscovery: true, include: [] }},
    }});
    let test_hydrates;
    try {{
      const test = (await tester.environments.client.transformRequest("/src/Page.jsx")).code;
      test_hydrates = test.includes("getNextElement");
    }} finally {{
      await tester.close();
    }}
    out.push({{
      client_hydrates: client.includes("getNextElement"),
      client_dom: client.includes("template("),
      client_effect: client.includes("effect("),
      ssr_server: ssr.includes("ssr)(") && !ssr.includes("template("),
      html,
      client_classname: /<p classname[ =>]/i.test(client) && !/<p class[ =>]/.test(client),
      refused,
      mesh_attribute: /setAttribute\([^,]+, "onclick"/.test(mesh),
      capture,
      src_extracted: src.includes("createServerReference"),
      lib_extracted: lib.includes("createServerReference"),
      test_hydrates,
      marked_once: /setAttribute\(\s*_el\$\w*,\s*"title",\s*\/\*@static\*\/\s*props\.t\s*\)/.test(marker),
      once_once: /setAttribute\(\s*_el\$\w*,\s*"data-once",\s*\/\*@once\*\/\s*props\.t\s*\)/.test(marker),
      show_built_in: !/createComponent\(\s*Show\b/.test(marker),
    }});
  }} finally {{
    await server.close();
  }}
}}
console.log(JSON.stringify(out));
"#,
        configs = serde_json::to_string(
            &configs
                .iter()
                .map(|(path, _)| path.display().to_string())
                .collect::<Vec<_>>()
        )
        .unwrap(),
        root = dir.display().to_string(),
    );
    let seen: Vec<Seen> = node(&dir, &script).iter().map(Seen::of).collect();
    assert_eq!(seen.len(), CONFIGS.len());
    let root = dir.to_string_lossy();
    for (((path, text), seen), plugin) in configs.iter().zip(&seen).zip(CONFIGS) {
        let read = compile(&path.to_string_lossy(), text)
            .unwrap_or_else(|| panic!("{plugin}: the reader proves nothing"));
        let render = &read.render;
        match render.hydratable {
            Known::Known(hydratable) => {
                assert_eq!(seen.client_hydrates, hydratable, "{plugin}: {seen:?}");
                if let Some(html) = &seen.html {
                    assert_eq!(html.contains("_hk="), hydratable, "{plugin}: {html}");
                }
            }
            Known::Unknown => panic!("{plugin}: `hydratable` is written in literals"),
        }
        match &render.generate {
            Known::Known(OutputMode::Web) => {
                assert!(seen.client_dom && seen.ssr_server, "{plugin}: {seen:?}");
                // What the rules that need a web output report, in both builds: `draggable`
                // as written (`draggable=""`), React's `className` as the attribute
                // `classname`, and every removed form a compile error.
                let html = seen.html.as_deref().expect("a server render");
                assert!(html.contains(" draggable"), "{plugin}: {html}");
                // (HTML attribute names are ASCII case-insensitive: the parser reads it as
                // `classname`, never the `class` attribute.)
                assert!(
                    html.to_ascii_lowercase().contains("<p classname=\"r\">"),
                    "{plugin}: {html}"
                );
                assert!(seen.client_classname, "{plugin}: {seen:?}");
                assert_eq!(seen.refused, [true; 6], "{plugin}: {seen:?}");
                assert!(seen.mesh_attribute, "{plugin}: {seen:?}");
            }
            Known::Known(OutputMode::Dom) => {
                assert!(seen.client_dom && !seen.ssr_server, "{plugin}: {seen:?}");
            }
            other => panic!("{plugin}: {other:?}"),
        }
        // Absent, the compiler's default (`effectWrapper: "effect"`): the reader says `true`.
        // Left unknown, nothing stands in for it (`Config::checks` lays no default under a
        // config read): here the plugin compiles no effect at all.
        match render.effect_wrapper.known() {
            Some(&effect) => assert_eq!(seen.client_effect, effect, "{plugin}: {seen:?}"),
            None => {
                assert!(plugin.contains("effectWrapper: !1"), "{plugin}");
                assert!(!seen.client_effect, "{plugin}: {seen:?}");
            }
        }
        // `staticMarker` and `builtIns`: what the reader says is what the plugin compiled with.
        // Only the attested marker writes a value once (where values are bound in an effect at
        // all), and an unbound `<Show>` is Solid's exactly when the list names it.
        match render.static_marker.known().map(String::as_str) {
            Some(marker) if seen.client_effect => {
                assert_eq!(seen.marked_once, marker == "@static", "{plugin}: {seen:?}");
                assert_eq!(seen.once_once, marker == "@once", "{plugin}: {seen:?}");
            }
            Some(_) => {}
            None => {
                assert!(plugin.contains("'@' + 'once'"), "{plugin}");
                // The default would say `@static`: the plugin compiled `@once`.
                assert!(seen.once_once && !seen.marked_once, "{plugin}: {seen:?}");
            }
        }
        if !plugin.contains("staticMarker") && !plugin.contains("builtIns") {
            assert_eq!(
                render.static_marker,
                Known::Known("@static".to_owned()),
                "{plugin}"
            );
            assert_eq!(
                render.built_ins,
                Known::Known(solid_project::Checks::default().built_ins),
                "{plugin}"
            );
        }
        let built_ins = render.built_ins.known().expect("written as literals");
        assert_eq!(
            seen.show_built_in,
            built_ins.iter().any(|name| name == "Show"),
            "{plugin}: {seen:?}"
        );
        // The test runner's compile spreads the same `solid` object.
        if let Some(runner) = &read.runner {
            assert_eq!(runner.static_marker, render.static_marker, "{plugin}");
            assert_eq!(runner.built_ins, render.built_ins, "{plugin}");
        }
        assert_eq!(
            read.server_functions, seen.src_extracted,
            "{plugin}: {seen:?}"
        );
        assert!(server_functions_hold(&root, &format!("{root}/src/fns.js")));
        assert!(!server_functions_hold(&root, &format!("{root}/lib/fns.js")));
        assert!(!seen.lib_extracted, "{plugin}: {seen:?}");
        // The pass rejects a capture in both builds wherever it runs.
        assert_eq!(
            seen.capture, [read.server_functions; 2],
            "{plugin}: {seen:?}"
        );
        // A server render exists where the reader says so (`ssr`, or `start`, whose server
        // entry renders the `Document` shell).
        if render.server_render == Known::Known(true) {
            assert!(
                plugin.contains("ssr: true") || plugin.contains("start: true"),
                "{plugin}"
            );
        }
        // A test runner's compile, where the reader says what it is.
        let runner = read.runner.as_ref().expect("no config of Vitest's here");
        match runner.hydratable {
            Known::Known(hydratable) => {
                assert_eq!(seen.test_hydrates, hydratable, "{plugin}: {seen:?}");
            }
            // Vitest's posture: `hydratable: false` whatever `ssr` says (the reader keeps it
            // unknown: Vitest may read another config, and `mode` is its).
            Known::Unknown => assert!(!seen.test_hydrates, "{plugin}: {seen:?}"),
        }
    }
    // The configs the reader refuses: each one's compile contradicts a reading of the options
    // it does read alone.
    let refused: Vec<_> = REFUSED
        .iter()
        .enumerate()
        .map(|(index, (plugin, ..))| {
            let path = dir.join(format!("vite.refused.{index}.js"));
            std::fs::write(&path, config(plugin)).unwrap();
            (path, "development")
        })
        .collect();
    let seen = node(&dir, &light(&dir, &refused));
    for (((path, _), seen), (plugin, solid, hydrates)) in refused.iter().zip(&seen).zip(REFUSED) {
        assert_eq!(
            compile(&path.to_string_lossy(), &config(plugin)),
            None,
            "{plugin}"
        );
        assert_ne!(lightly(seen), (solid, hydrates), "{plugin}: {seen}");
    }
    let _ = std::fs::remove_dir_all(&dir);
    // A config other than the root's `vite.config.*` loaded: a build's `--config` (B4) and
    // Vitest's own config (its test mode), where the root's says otherwise. `root_compile`
    // refuses the app, or its test runner's modules.
    let elsewhere =
        std::env::temp_dir().join(format!("solid-equiv-elsewhere-{}", std::process::id()));
    for (name, root, other, file, mode) in [
        (
            "config",
            "solid()",
            "solid({ ssr: true })",
            "vite.ssr.config.js",
            "development",
        ),
        (
            "vitest",
            "solid({ solid: { hydratable: false } })",
            "solid({ solid: { hydratable: true } })",
            "vitest.config.js",
            "test",
        ),
    ] {
        let dir = elsewhere.join(name);
        project(&dir);
        std::fs::write(dir.join("vite.config.js"), config(root)).unwrap();
        std::fs::write(dir.join(file), config(other)).unwrap();
        // (Read before the probe's script, which names Vite, is written beside it.)
        let found = root_compile(&dir);
        let seen = node(&dir, &light(&dir, &[(dir.join(file), mode)]));
        let (solid, hydrates) = lightly(&seen[0]);
        assert!(solid, "{name}");
        let read = compile("/vite.config.js", &config(root)).unwrap();
        let said = if mode == "test" {
            read.runner.as_ref().unwrap().hydratable.clone()
        } else {
            read.render.hydratable.clone()
        };
        assert_eq!(said, Known::Known(!hydrates), "{name}");
        if mode == "test" {
            assert_eq!(found.expect("the app's").runner, None, "{name}");
        } else {
            assert_eq!(found, None, "{name}");
        }
    }
    let _ = std::fs::remove_dir_all(&elsewhere);
}

/// The configs whose `import.meta.env.SSR` the reader attests (`RenderConfig::vite_env`, C3
/// (b)), each with the config's text after its plugins.
const ENV_ATTESTED: [&str; 4] = [
    "",
    ", resolve: { alias: { '~': '/src' }, dedupe: ['solid-js'] }",
    ", server: { port: 3000 }, build: { outDir: 'out' }",
    ", test: { environment: 'node' }",
];

/// Configs the reader refuses for it, each moving Solid's resolution in the SSR environment:
/// the flag then is not the build's. (It also refuses keys it does not read, `define` among
/// them, though Vite 8 keeps its own `SSR` over a `define` of it.)
const ENV_REFUSED: [&str; 2] = [
    ", ssr: { resolve: { conditions: ['browser'], externalConditions: ['browser'] } }",
    ", environments: { ssr: { resolve: { conditions: ['browser'], externalConditions: ['browser'] } } }",
];

/// C3 (b): where the reader attests Vite's flags, `import.meta.env.SSR` is `true` exactly where
/// Solid's server entry runs (`isServer` true) and `false` where its browser entry does, in the
/// dev server (the SSR environment's module evaluated, the client's transformed and its
/// prebundled `@solidjs/web` read) and in a build (the client's bundle and the server's, the
/// latter evaluated by Node). Where it refuses, a config shows the two apart.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_attested_ssr_flag_is_the_build_s() {
    let dir = std::env::temp_dir().join(format!("solid-equiv-env-{}", std::process::id()));
    project(&dir);
    std::fs::write(
        dir.join("src/env.js"),
        "import { isServer } from '@solidjs/web';\nexport const flags = { ssr: import.meta.env.SSR, server: isServer };\n",
    )
    .unwrap();
    let text = |rest: &str| {
        format!(
            "import solid from '@solidjs/vite-plugin';\nexport default {{ plugins: [solid({{ ssr: true }})]{rest} }};\n"
        )
    };
    let mut files = Vec::new();
    for (index, rest) in ENV_ATTESTED.iter().chain(&ENV_REFUSED).enumerate() {
        let path = dir.join(format!("vite.env.{index}.js"));
        std::fs::write(&path, text(rest)).unwrap();
        files.push(path.display().to_string());
    }
    let script = format!(
        r#"import {{ build, createServer }} from "vite";
const root = {root:?};
const out = [];
for (const configFile of {files}) {{
  const server = await createServer({{
    root, configFile, logLevel: "silent", appType: "custom",
    server: {{ middlewareMode: true, hmr: false, watch: null }},
    optimizeDeps: {{ noDiscovery: true, include: [] }},
  }});
  try {{
    const ssr = (await server.ssrLoadModule("/src/env.js")).flags;
    const client = (await server.environments.client.transformRequest("/src/env.js")).code;
    const meta = server.environments.client.depsOptimizer?.metadata;
    const web = meta && (meta.optimized["@solidjs/web"] ?? meta.discovered["@solidjs/web"]);
    out.push({{
      ssr_flag: ssr.ssr,
      ssr_server: ssr.server,
      client_flag_false: client.includes('"SSR": false'),
      client_browser_entry: !!web && /\/dist\/web(\.dev)?\.js$/.test(web.src),
    }});
  }} finally {{
    await server.close();
  }}
}}
// Builds last: a build sets `NODE_ENV` for the process.
for (const [index, configFile] of {files}.entries()) {{
  const bundle = async (ssr) => {{
    const result = await build({{
      root, configFile, logLevel: "silent",
      build: {{ write: false, minify: false, ssr: ssr ? "src/env.js" : false,
        lib: ssr ? undefined : {{ entry: "src/env.js", formats: ["es"] }} }},
    }});
    return (Array.isArray(result) ? result[0] : result).output[0].code;
  }};
  const client = await bundle(false);
  const server = await bundle(true);
  const file = `${{root}}/built-${{index}}.mjs`;
  (await import("node:fs")).writeFileSync(file, server);
  const flags = (await import(file)).flags;
  Object.assign(out[index], {{
    built_client: /ssr: false,\s*server: false/.test(client),
    built_ssr_flag: flags.ssr,
    built_ssr_server: flags.server,
  }});
}}
console.log(JSON.stringify(out));
"#,
        files = serde_json::to_string(&files).unwrap(),
        root = dir.display().to_string(),
    );
    let seen = node(&dir, &script);
    for (index, rest) in ENV_ATTESTED.iter().chain(&ENV_REFUSED).enumerate() {
        let seen = &seen[index];
        let flag = |name: &str| {
            seen[name]
                .as_bool()
                .unwrap_or_else(|| panic!("{name}: {seen}"))
        };
        let read = compile("/app/vite.config.js", &text(rest)).expect("a compile read");
        if index < ENV_ATTESTED.len() {
            assert_eq!(read.render.vite_env, Known::Known(true), "{rest}");
            assert!(flag("ssr_flag") && flag("ssr_server"), "{rest}: {seen}");
            assert!(
                flag("client_flag_false") && flag("client_browser_entry"),
                "{rest}: {seen}"
            );
            assert!(flag("built_client"), "{rest}: {seen}");
            assert!(
                flag("built_ssr_flag") && flag("built_ssr_server"),
                "{rest}: {seen}"
            );
        } else {
            assert_eq!(read.render.vite_env, Known::Unknown, "{rest}");
            // The flag and Solid's entry apart in the SSR environment.
            assert_ne!(flag("ssr_flag"), flag("ssr_server"), "{rest}: {seen}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Configs' text after their plugins, for the optimizer (M13, W5), each with whether Vite 8's
/// production build of `null.x` deletes the read: the reader's `property_reads_kept` `true`
/// must keep it, and the text check must name every config that deletes it.
const OPTIMIZER: [(&str, bool); 12] = [
    ("", false),
    (", build: { sourcemap: true }", false),
    (", build: { minify: false }", false),
    (", build: { minify: true }", false),
    (", build: { minify: 'oxc' }", false),
    (", build: { minify: 'esbuild' }", false),
    (
        ", build: { rollupOptions: { input: 'src/throw.js' } }",
        false,
    ),
    (
        ", build: { rollupOptions: { treeshake: { propertyReadSideEffects: false } } }",
        true,
    ),
    (
        ", build: { rolldownOptions: { treeshake: { propertyReadSideEffects: false } } }",
        true,
    ),
    (
        ", build: { rolldownOptions: { output: { minify: { compress: { treeshake: { propertyReadSideEffects: false } } } } } }",
        true,
    ),
    // Through a variable: the reader proves nothing of it, the text check still names it.
    (", build: { rolldownOptions: { treeshake } }", true),
    (
        ", build: { rolldownOptions: { treeshake: { ...treeshake } } }",
        true,
    ),
];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_attested_optimizer_is_the_build_s() {
    use solid_project::builds::compile::may_drop_property_reads;
    let dir = std::env::temp_dir().join(format!("solid-equiv-optimizer-{}", std::process::id()));
    project(&dir);
    std::fs::write(
        dir.join("src/throw.js"),
        "export function f() { null.x; return 'AFTER'; }\nexport function g() { undefined.y; return 'AFTER2'; }\n",
    )
    .unwrap();
    let mut configs = Vec::new();
    for (index, (rest, _)) in OPTIMIZER.iter().enumerate() {
        let path = dir.join(format!("vite.config.{index}.js"));
        let text = format!(
            "import solid from '@solidjs/vite-plugin';\nconst treeshake = {{ propertyReadSideEffects: false }};\nexport default {{ plugins: [solid()]{rest} }};\n"
        );
        std::fs::write(&path, &text).unwrap();
        configs.push((path, text));
    }
    let script = format!(
        r#"import {{ build }} from "vite";
const out = [];
for (const configFile of {configs}) {{
  const result = await build({{
    root: {root:?}, configFile, logLevel: "silent",
    build: {{ write: false, lib: {{ entry: "src/throw.js", formats: ["es"] }} }},
  }});
  const code = (Array.isArray(result) ? result[0] : result).output[0].code;
  out.push({{ kept: code.includes("null.x") && code.includes(".y"), code }});
}}
console.log(JSON.stringify(out));
"#,
        configs = serde_json::to_string(
            &configs
                .iter()
                .map(|(path, _)| path.display().to_string())
                .collect::<Vec<_>>()
        )
        .unwrap(),
        root = dir.display().to_string(),
    );
    let seen = node(&dir, &script);
    assert_eq!(seen.len(), OPTIMIZER.len());
    for (((path, text), seen), (rest, drops)) in configs.iter().zip(&seen).zip(OPTIMIZER) {
        let kept = seen["kept"].as_bool().expect("kept");
        // The table is the build's (so the probe is not vacuous: some configs drop the read).
        assert_eq!(kept, !drops, "{rest}: {}", seen["code"]);
        let read = compile(&path.to_string_lossy(), text);
        if read.as_ref().map(|read| &read.render.property_reads_kept) == Some(&Known::Known(true)) {
            assert!(kept, "{rest}: attested kept, the build drops it");
        }
        if !kept {
            assert!(
                may_drop_property_reads(text),
                "{rest}: the text check misses it"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
