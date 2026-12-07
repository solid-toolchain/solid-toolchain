//! `solid/jsx-no-script-url` against the real checker (the typed probe, #80): every report must
//! stand where TypeScript accepts the attribute, so a new diagnostic is never a duplicate of
//! TypeScript's own error. On a native element the type question is TypeScript's verdict on
//! the attribute (`Ask::Rejected` for TS2322 starting in it): a value TypeScript types `string`
//! by construction is reported unless it is known to reject it, any other value only where it
//! is known to accept it. On a component's render site whose prop the component forwards, it is
//! whether TypeScript reports anything starting in the site's element (`Ask::Reported`). The real rule runs through the project store with this type layer, on a
//! scratch project with Solid 2.0.4's own types (the repository's `node_modules`: `pnpm
//! install` first), compiled for the DOM, the server's build not ruled out.
//!
//! Each row's `tsc` column is what `tsc -p . --pretty false` (`typescript@6.0.3`; `strict`, `jsx:
//! preserve`, `jsxImportSource: @solidjs/web`, `moduleResolution: bundler`, `allowJs`,
//! `checkJs`) reported on the row, recorded once from these sources; `reported` is what the
//! rule must then show, by message (`RUNS`, `SUBMITS`, `HELD`). The rows are the shapes #80
//! changed (a known start beside `&&`/`||`, a test of known start, a mode that keeps `href`
//! beside `prop:href`, `xlink:href`, the inert sinks' messages) and the spellings TypeScript
//! rejects, beside the plain reports they must agree with.

use std::path::{Path, PathBuf};

use solid_check::RuleSetting;
use solid_kernel::Severity;
use solid_project::{Checks, Project, TypeOracle};
use solid_resolve::{NodeResolver, ResolveOptions};
use solid_semantic::host::{Known, OutputMode, RenderConfig};

struct Row {
    name: &'static str,
    /// The component's JSX: `(code: string, c: boolean) => …`.
    jsx: &'static str,
    tsc: &'static str,
    /// The messages the rule shows.
    reported: &'static [&'static str],
}

/// Following the URL runs it.
const RUNS: &str = "runs";
/// It runs when the element submits a form.
const SUBMITS: &str = "submits";
/// The attribute holds it.
const HELD: &str = "held";

const ROWS: &[Row] = &[
    Row {
        name: "literal",
        jsx: r#"<a href="javascript:void(0)">x</a>"#,
        tsc: "none",
        reported: &[RUNS],
    },
    Row {
        name: "template",
        jsx: r#"<a href={`javascript:${code}`}>x</a>"#,
        tsc: "none",
        reported: &[RUNS],
    },
    // A known start is truthy: `&&` gives its right operand, `||` keeps it (opus-pr19-r2 3).
    Row {
        name: "and_safe",
        jsx: r#"<a href={`javascript:${code}` && "/safe"}>x</a>"#,
        tsc: "none",
        reported: &[],
    },
    Row {
        name: "or_safe",
        jsx: r#"<a href={`javascript:${code}` || "/safe"}>x</a>"#,
        tsc: "none",
        reported: &[RUNS],
    },
    Row {
        name: "test_known",
        jsx: r#"<a href={`javascript:${code}` ? "/safe" : "/other"}>x</a>"#,
        tsc: "none",
        reported: &[],
    },
    Row {
        name: "conditional",
        jsx: r#"<a href={c ? "javascript:a()" : "/"}>x</a>"#,
        tsc: "none",
        reported: &[RUNS],
    },
    // An imported constant (#115/#125): `./urls` exports `L = "javascript:void(0)"`. Silent
    // since #244: TypeScript may reject the value at its declaration in the other module, where
    // no question about this file reaches (`BAD` in `DECLARED`).
    Row {
        name: "imported",
        jsx: "<a href={L}>x</a>",
        tsc: "none",
        reported: &[],
    },
    Row {
        name: "upper",
        jsx: r#"<a HREF="javascript:void(0)">x</a>"#,
        tsc: "TS2322",
        reported: &[],
    },
    Row {
        name: "xlink",
        jsx: r#"<svg><a xlink:href="javascript:void(0)" /></svg>"#,
        tsc: "TS2322",
        reported: &[],
    },
    Row {
        name: "svg_href",
        jsx: r#"<svg><a href="javascript:void(0)" /></svg>"#,
        tsc: "none",
        reported: &[RUNS],
    },
    // The server's markup omits `prop:` and keeps `href`; two names, no TS17001. The probe's
    // host leaves the server render unknown (a client-only project would never hold the URL:
    // the DOM sets the property before inserting the link), so the rule is silent here; a
    // known server render reports it (`writers` in solid_check's tests).
    Row {
        name: "prop_beside",
        jsx: r#"<div><a href="javascript:void(0)" prop:href="/">x</a></div>"#,
        tsc: "none",
        reported: &[],
    },
    Row {
        name: "duplicate",
        jsx: r#"<a href="/" href="javascript:void(0)">x</a>"#,
        tsc: "TS17001",
        reported: &[],
    },
    Row {
        name: "cast_number",
        jsx: r#"<a href={"javascript:x" as unknown as number}>x</a>"#,
        tsc: "TS2322 (at the value)",
        reported: &[],
    },
    Row {
        name: "iframe",
        jsx: r#"<div><iframe src="javascript:void(0)" /></div>"#,
        tsc: "none",
        reported: &[RUNS],
    },
    // The element's own attributes leave it inert (opus-pr19-r2 7).
    Row {
        name: "srcdoc",
        jsx: r#"<div><iframe src="javascript:void(0)" srcdoc="<p>x</p>" /></div>"#,
        tsc: "none",
        reported: &[HELD],
    },
    Row {
        name: "sandbox",
        jsx: r#"<div><iframe src="javascript:void(0)" sandbox="" /></div>"#,
        tsc: "none",
        reported: &[HELD],
    },
    Row {
        name: "formaction",
        jsx: r#"<div><button formaction="javascript:void(0)">b</button></div>"#,
        tsc: "none",
        reported: &[SUBMITS],
    },
    Row {
        name: "button_type",
        jsx: r#"<div><button type="button" formaction="javascript:void(0)">b</button></div>"#,
        tsc: "none",
        reported: &[HELD],
    },
    Row {
        name: "input_plain",
        jsx: r#"<div><input formaction="javascript:void(0)" /></div>"#,
        tsc: "none",
        reported: &[HELD],
    },
    Row {
        name: "input_submit",
        jsx: r#"<div><input type="submit" formaction="javascript:void(0)" /></div>"#,
        tsc: "none",
        reported: &[SUBMITS],
    },
    Row {
        name: "cite",
        jsx: r#"<div><q cite="javascript:void(0)">q</q></div>"#,
        tsc: "none",
        reported: &[HELD],
    },
];

/// A module of its own (#244): a value read from a declaration, which TypeScript may reject
/// there, outside the element. `./urls` also exports `SafeUrl` (`` `https://${string}` ``) and
/// `BAD: SafeUrl = "javascript:x"` (TS2322 in that module).
struct Declared {
    name: &'static str,
    module: &'static str,
    tsc: &'static str,
    reported: &'static [&'static str],
}

const DECLARED: &[Declared] = &[
    // TypeScript rejects the value where it is declared: its error, not the rule's.
    Declared {
        name: "const_annotated_rejected",
        module: "import type { SafeUrl } from \"./urls\";\nconst U: SafeUrl = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n",
        tsc: "TS2322 (at U)",
        reported: &[],
    },
    Declared {
        name: "const_satisfies_rejected",
        module: "import type { SafeUrl } from \"./urls\";\nconst U = \"javascript:x\" satisfies SafeUrl;\nexport const v = () => <a href={U}>x</a>;\n",
        tsc: "TS1360 (at the type)",
        reported: &[],
    },
    Declared {
        name: "const_after_rejected",
        module: "import type { SafeUrl } from \"./urls\";\nexport const v = () => <a href={U}>x</a>;\nconst U: SafeUrl = \"javascript:x\";\n",
        tsc: "TS2322 (at U)",
        reported: &[],
    },
    Declared {
        name: "satisfies_in_element",
        module: "import type { SafeUrl } from \"./urls\";\nexport const v = () => <a href={\"javascript:x\" satisfies SafeUrl}>x</a>;\n",
        tsc: "TS1360 (at the type)",
        reported: &[],
    },
    // TypeScript accepts the declaration: the rule's.
    Declared {
        name: "const_plain",
        module: "const U = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n",
        tsc: "none",
        reported: &[RUNS],
    },
    Declared {
        name: "const_string",
        module: "const U: string = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n",
        tsc: "none",
        reported: &[RUNS],
    },
    Declared {
        name: "const_accepting",
        module: "const U: `javascript:${string}` = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n",
        tsc: "none",
        reported: &[RUNS],
    },
    // An `as` to a type the value's widened `string` is comparable with: no TS2352.
    Declared {
        name: "const_as",
        module: "import type { SafeUrl } from \"./urls\";\nconst U = \"javascript:x\" as SafeUrl;\nexport const v = () => <a href={U}>x</a>;\n",
        tsc: "none",
        reported: &[RUNS],
    },
    Declared {
        name: "const_as_const",
        module: "const U = \"javascript:x\" as const;\nexport const v = () => <a href={U}>x</a>;\n",
        tsc: "none",
        reported: &[RUNS],
    },
    // A TypeScript error elsewhere (the S10 shapes): each declaration the rule does not follow
    // is silent, whether TypeScript rejects it or not.
    Declared {
        name: "let_rejected",
        module: "import type { SafeUrl } from \"./urls\";\nlet U: SafeUrl = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n",
        tsc: "TS2322 (at U)",
        reported: &[],
    },
    Declared {
        name: "imported_rejected",
        module: "import { BAD } from \"./urls\";\nexport const v = () => <a href={BAD}>x</a>;\n",
        tsc: "none (TS2322 in ./urls)",
        reported: &[],
    },
    Declared {
        name: "destructured_rejected",
        module: "import type { SafeUrl } from \"./urls\";\nconst { U }: { U: SafeUrl } = { U: \"javascript:x\" };\nexport const v = () => <a href={U}>x</a>;\n",
        tsc: "TS2322 (at the property)",
        reported: &[],
    },
    Declared {
        name: "enum_member",
        module: "enum E { U = \"javascript:x\" }\nexport const v = () => <a href={E.U}>x</a>;\n",
        tsc: "none",
        reported: &[],
    },
    Declared {
        name: "as_const_rejected",
        module: "import type { SafeUrl } from \"./urls\";\nconst U: SafeUrl = \"javascript:x\" as const;\nexport const v = () => <a href={U}>x</a>;\n",
        tsc: "TS2322 (at U)",
        reported: &[],
    },
    Declared {
        name: "namespace_rejected",
        module: "import type { SafeUrl } from \"./urls\";\nnamespace N { export const U: SafeUrl = \"javascript:x\"; }\nexport const v = () => <a href={N.U}>x</a>;\n",
        tsc: "TS2322 (at U)",
        reported: &[],
    },
];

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

fn kind(message: &str) -> &'static str {
    if message.ends_with("the browser runs it as script. For security, don't use `javascript:` URLs: use an event handler instead.") {
        RUNS
    } else if message.ends_with("the browser runs it as script when this element submits a form to it. For security, don't use `javascript:` URLs: use an event handler instead.") {
        SUBMITS
    } else if message.ends_with("the attribute holds a URL, and this one is script. Don't use `javascript:` URLs: use a real URL.") {
        HELD
    } else {
        panic!("{message}")
    }
}

#[test]
fn reports_stand_where_typescript_accepts_the_attribute() {
    let root = std::env::temp_dir().join(format!("solid-types-script-url-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    std::fs::write(
        root.join("tsconfig.json"),
        r#"{ "compilerOptions": { "strict": true, "noEmit": true, "jsx": "preserve", "jsxImportSource": "@solidjs/web", "module": "esnext", "moduleResolution": "bundler", "target": "esnext", "skipLibCheck": true, "allowJs": true, "checkJs": true }, "include": ["src"] }"#,
    )
    .unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    link(&installed("solid-js"), &root.join("node_modules/solid-js"));
    link(
        &installed("@solidjs/web"),
        &root.join("node_modules/@solidjs/web"),
    );
    let mut files: Vec<(String, String)> = Vec::new();
    let urls = "export const L = \"javascript:void(0)\";\nexport type SafeUrl = `https://${string}`;\nexport const BAD: SafeUrl = \"javascript:x\";\n";
    let path = root.join("src/urls.ts");
    std::fs::write(&path, urls).unwrap();
    files.push((path.to_string_lossy().into_owned(), urls.to_owned()));
    // Modules the forwarded rows import: props types, a component of another module.
    for (name, text) in [
        (
            "types.ts",
            "export type SafeUrl = `https://${string}`;\nexport interface BrandProps { to: string & { readonly __brand: \"safe\" } }\nexport interface TplProps { to: SafeUrl }\n",
        ),
        (
            "ui.tsx",
            "export function Link(props: { to: `https://${string}` }) { return <a href={props.to}>x</a>; }\n",
        ),
    ] {
        let path = root.join(format!("src/{name}"));
        std::fs::write(&path, text).unwrap();
        files.push((path.to_string_lossy().into_owned(), text.to_owned()));
    }
    let mut expected: Vec<(String, &'static str, Vec<&'static str>)> = Vec::new();
    let mut add = |name: &str, text: String, tsc: &'static str, reported: Vec<&'static str>| {
        // A name with its extension (`.jsx`) as is, else a `.tsx` file.
        let path = match name.ends_with(".jsx") {
            true => root.join(format!("src/{name}")),
            false => root.join(format!("src/{name}.tsx")),
        };
        std::fs::write(&path, &text).unwrap();
        let path = path.to_string_lossy().into_owned();
        files.push((path.clone(), text));
        expected.push((path, tsc, reported));
    };
    for row in ROWS {
        add(
            row.name,
            format!(
                "import {{ L }} from \"./urls\";\nexport const v = (code: string, c: boolean) => {};\nvoid L;\n",
                row.jsx
            ),
            row.tsc,
            row.reported.to_vec(),
        );
    }
    for row in DECLARED {
        add(
            row.name,
            row.module.to_owned(),
            row.tsc,
            row.reported.to_vec(),
        );
    }
    // A file TypeScript does not check: every spelling that lands in the sink is the rule's.
    for (name, jsx, reported) in [
        (
            "nocheck_upper",
            r#"<a HREF="javascript:void(0)">x</a>"#,
            vec![RUNS],
        ),
        (
            "nocheck_xlink",
            r#"<div><svg><a xlink:href="javascript:void(0)" /></svg></div>"#,
            vec![RUNS],
        ),
        (
            "nocheck_and_safe",
            r#"<a href={`javascript:${code}` && "/safe"}>x</a>"#,
            vec![],
        ),
    ] {
        add(
            name,
            format!("// @ts-nocheck\nexport const v = (code: string) => {jsx};\n"),
            "none (unchecked)",
            reported,
        );
    }
    // A prop a component forwards (#80 item 1), reported at the site only where TypeScript
    // reports nothing starting in the site's element: its props type may reject the value at
    // the attribute, at the tag (a branded or conditional type) or at another attribute (an
    // overload, a prop typed from this one), and one resolved per call (generic, overloaded)
    // is not judged at all. The `tsc` column: `typescript@7.0.2`, the same options.
    for (name, text, tsc, reported) in [
        (
            "fw_plain",
            "function Link(props: { to: string }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "none",
            vec![RUNS],
        ),
        (
            "fw_brand",
            "type Safe<T extends string> = T extends `javascript:${string}` ? { error: \"no script urls\" } : unknown;\nfunction Link<T extends string>(props: { to: T } & Safe<T>) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "TS2322 at the tag",
            vec![],
        ),
        (
            "fw_generic3",
            "function Link<T extends string>(props: { to: T } & (T extends `javascript:${string}` ? { bad: never } : {})) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "TS2322 at the tag",
            vec![],
        ),
        (
            "fw_generic2",
            "function Link<T extends string>(props: { to: T; ok: T extends `javascript:${string}` ? never : true }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" ok={true} />;\n",
            "TS2322 at ok",
            vec![],
        ),
        (
            "fw_overload",
            "function Link(props: { to: `https://${string}`; kind?: \"a\" }): any;\nfunction Link(props: { to: string; kind: \"b\" }): any;\nfunction Link(props: any) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" kind=\"a\" />;\n",
            "TS2769 at kind",
            vec![],
        ),
        (
            "fw_overload_at",
            "function Link(props: { to: string; kind: \"b\" }): any;\nfunction Link(props: { to: `https://${string}`; kind?: \"a\" }): any;\nfunction Link(props: any) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link kind=\"a\" to=\"javascript:x\" />;\n",
            "TS2769 at to",
            vec![],
        ),
        // A mapped type: rejected at the attribute.
        (
            "fw_mapped",
            "type Urls = { [K in \"to\"]: `https://${string}` };\nfunction Link(props: { title?: string } & Urls) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "TS2322 at to",
            vec![],
        ),
        (
            "fw_mapped_ok",
            "type Urls = { [K in \"to\"]: string };\nfunction Link(props: { title?: string } & Urls) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "none",
            vec![RUNS],
        ),
        // A `satisfies` on the site's props object: a spread, never judged.
        (
            "fw_satisfies",
            "function Link(props: { to: string }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link {...({ to: \"javascript:x\" } satisfies { to: `https://${string}` })} />;\n",
            "TS2322 in the spread",
            vec![],
        ),
        // JSDoc types in a checked `.jsx`.
        (
            "fw_jsdoc.jsx",
            "// @ts-check\n/** @param {{ to: `https://${string}` }} props */\nfunction Link(props) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "TS2322 at to",
            vec![],
        ),
        (
            "fw_jsdoc_ok.jsx",
            "// @ts-check\n/** @param {{ to: string }} props */\nfunction Link(props) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "none",
            vec![RUNS],
        ),
        // Generic, accepted: still not judged (a default type parameter, an explicit argument).
        (
            "fw_default",
            "function Link<T extends string = string>(props: { to: T }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "none",
            vec![],
        ),
        (
            "fw_explicit",
            "function Link<T extends string>(props: { to: T }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link<\"javascript:x\"> to=\"javascript:x\" />;\n",
            "none",
            vec![],
        ),
        // `Component<P>` of a union: rejected at the tag, not generic.
        (
            "fw_union",
            "import type { Component } from \"solid-js\";\ntype P = { to: string; kind: \"a\" } | { to: `https://${string}`; kind: \"b\" };\nconst Link: Component<P> = (props) => <a href={props.to}>x</a>;\nexport const A = () => <Link to=\"javascript:x\" kind=\"b\" />;\n",
            "TS2322 at the tag",
            vec![],
        ),
        (
            "fw_union_ok",
            "import type { Component } from \"solid-js\";\ntype P = { to: string; kind: \"a\" } | { to: `https://${string}`; kind: \"b\" };\nconst Link: Component<P> = (props) => <a href={props.to}>x</a>;\nexport const A = () => <Link to=\"javascript:x\" kind=\"a\" />;\n",
            "none",
            vec![RUNS],
        ),
    ] {
        add(name, text.to_owned(), tsc, reported);
    }
    // Round 4: props types from other modules, `Component`'s aliases, JSDoc, generics and
    // overloads the syntactic refusal does not see (the element gate does), and a value
    // declared outside the element (a `const`: never judged, its declaration may carry
    // TypeScript's error). Written in the element: a template of literals, parentheses, `as
    // const`, `as SafeUrl` (a cast `tsc` 7.0.2 allows: a string literal and the template type
    // are comparable, so nothing is reported and the URL lands).
    for (name, text, tsc, reported) in [
        (
            "r4_tpl_literals",
            "function Link(props: { to: string }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to={`${\"javascript:\"}x`} />;\n",
            "none",
            vec![RUNS],
        ),
        (
            "r4_parens",
            "function Link(props: { to: string }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to={(\"javascript:x\")} />;\n",
            "none",
            vec![RUNS],
        ),
        (
            "r4_as_const",
            "function Link(props: { to: string }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to={\"javascript:x\" as const} />;\n",
            "none",
            vec![RUNS],
        ),
        (
            "r4_as_safe",
            "type SafeUrl = `https://${string}`;\nfunction Link(props: { to: string }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to={\"javascript:x\" as SafeUrl} />;\n",
            "none: TypeScript allows the cast",
            vec![RUNS],
        ),
        (
            "r4_annot_generic",
            "import type { JSX } from \"@solidjs/web\";\ntype Safe<T extends string> = T extends `javascript:${string}` ? { error: \"no\" } : unknown;\nconst Link: <T extends string>(p: { to: T } & Safe<T>) => JSX.Element = (props) => <a href={props.to}>x</a>;\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "TS2322 at the tag",
            vec![],
        ),
        (
            "r4_annot_generic_ok",
            "import type { JSX } from \"@solidjs/web\";\nconst Link: <T extends string>(p: { to: T }) => JSX.Element = (props) => <a href={props.to}>x</a>;\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "none",
            vec![RUNS],
        ),
        (
            "r4_annot_overload",
            "import type { JSX } from \"@solidjs/web\";\nconst Link: { (p: { to: `https://${string}`; kind?: \"a\" }): JSX.Element; (p: { to: string; kind: \"b\" }): JSX.Element } = (props: { to: string }) => <a href={props.to}>x</a>;\nexport const A = () => <Link to=\"javascript:x\" kind=\"a\" />;\n",
            "TS2769 at kind",
            vec![],
        ),
        (
            "r4_child_err",
            "function Link(props: { to: string; children?: any }) { return <a href={props.to}>{props.children}</a>; }\nexport const A = () => <div><Link to=\"javascript:x\">{(1 as string)}</Link></div>;\n",
            "TS2352 in the child",
            vec![],
        ),
        (
            "r4_comp_safe",
            "import type { Component } from \"solid-js\";\ntype SafeUrl = `https://${string}`;\nconst Link: Component<{ to: SafeUrl }> = (props) => <a href={props.to}>x</a>;\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "TS2322 at to",
            vec![],
        ),
        (
            "r4_comp_safe_expr",
            "import type { Component } from \"solid-js\";\ntype SafeUrl = `https://${string}`;\nconst Link: Component<{ to: SafeUrl }> = (props) => <a href={props.to}>x</a>;\nexport const A = () => <Link to={\"javascript:x\"} />;\n",
            "TS2322 at to",
            vec![],
        ),
        (
            "r4_compprops",
            "import type { ComponentProps } from \"solid-js\";\nfunction Other(props: { to: `https://${string}` }) { return <b>{props.to}</b>; }\nfunction Link(props: ComponentProps<typeof Other>) { return <a href={props.to}>x</a>; }\nexport const A = () => <><Other to=\"https://x\" /><Link to=\"javascript:x\" /></>;\n",
            "TS2322 at to",
            vec![],
        ),
        (
            "r4_const_annot",
            "type SafeUrl = `https://${string}`;\nconst U: SafeUrl = \"javascript:x\";\nfunction Link(props: { to: string }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to={U} />;\n",
            "TS2322 at U, outside the element",
            vec![],
        ),
        // The native path asks from the attribute through the `const` read (#244): silent.
        (
            "r4_const_annot_native",
            "type SafeUrl = `https://${string}`;\nconst U: SafeUrl = \"javascript:x\";\nexport const A = () => <a href={U}>x</a>;\n",
            "TS2322 at U, outside the element",
            vec![],
        ),
        (
            "r4_const_satisfies",
            "type SafeUrl = `https://${string}`;\nconst U = \"javascript:x\" satisfies SafeUrl;\nfunction Link(props: { to: string }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to={U} />;\n",
            "TS1360 at the satisfies type, outside the element",
            vec![],
        ),
        (
            "r4_enum_to",
            "enum U { S = \"javascript:x\" }\nfunction Link(props: { to: `https://${string}` }) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to={U.S} />;\n",
            "TS2322 at to",
            vec![],
        ),
        (
            "r4_fnexpr_generic",
            "type Safe<T extends string> = T extends `javascript:${string}` ? { error: \"no\" } : unknown;\nconst Link = function <T extends string>(props: { to: T } & Safe<T>) { return <a href={props.to}>x</a>; };\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "TS2322 at the tag",
            vec![],
        ),
        (
            "r4_imp_brand",
            "import type { BrandProps } from \"./types\";\nfunction Link(props: BrandProps) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "TS2322 at to",
            vec![],
        ),
        (
            "r4_imp_tpl",
            "import type { TplProps } from \"./types\";\nfunction Link(props: TplProps) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "TS2322 at to",
            vec![],
        ),
        (
            "r4_jsdoc_imp.jsx",
            "// @ts-check\n/** @param {import(\"./types\").TplProps} props */\nfunction Link(props) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "TS2322 at to",
            vec![],
        ),
        (
            "r4_jsdoc_overload.jsx",
            "// @ts-check\n/**\n * @overload\n * @param {{ to: `https://${string}`, kind?: \"a\" }} props\n * @returns {any}\n */\n/**\n * @overload\n * @param {{ to: string, kind: \"b\" }} props\n * @returns {any}\n */\n/** @param {any} props */\nfunction Link(props) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" kind=\"a\" />;\n",
            "TS2769 at kind",
            vec![],
        ),
        (
            "r4_jsdoc_template.jsx",
            "// @ts-check\n/** @template {string} T @param {{ to: T, ok: T extends `javascript:${string}` ? never : true }} props */\nfunction Link(props) { return <a href={props.to}>x</a>; }\nexport const A = () => <Link to=\"javascript:x\" ok={true} />;\n",
            "TS2322 at ok",
            vec![],
        ),
        (
            "r4_jsdoc_type.jsx",
            "// @ts-check\n/** @type {import(\"solid-js\").Component<{ to: `https://${string}` }>} */\nconst Link = (props) => <a href={props.to}>x</a>;\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "TS2322 at to",
            vec![],
        ),
        (
            "r4_ns_tag",
            "import * as ui from \"./ui\";\nfunction Link(props: { to: string }) { return <a href={props.to}>x</a>; }\nconst loc = { Link };\nexport const A = () => <><ui.Link to=\"javascript:x\" /><loc.Link to=\"javascript:x\" /></>;\n",
            "TS2322 at ui.Link's to",
            vec![],
        ),
        (
            "r4_parent_comp",
            "import type { ParentComponent } from \"solid-js\";\ntype SafeUrl = `https://${string}`;\nconst Link: ParentComponent<{ to: SafeUrl }> = (props) => <a href={props.to}>{props.children}</a>;\nexport const A = () => <Link to=\"javascript:x\">hi</Link>;\n",
            "TS2322 at to",
            vec![],
        ),
        (
            "r4_parent_comp_ok",
            "import type { ParentComponent } from \"solid-js\";\nconst Link: ParentComponent<{ to: string }> = (props) => <a href={props.to}>{props.children}</a>;\nexport const A = () => <Link to=\"javascript:x\">hi</Link>;\n",
            "none",
            vec![RUNS],
        ),
        (
            "r4_void_comp",
            "import type { VoidComponent } from \"solid-js\";\ntype SafeUrl = `https://${string}`;\nconst Link: VoidComponent<{ to: SafeUrl }> = (props) => <a href={props.to}>x</a>;\nexport const A = () => <Link to=\"javascript:x\" />;\n",
            "TS2322 at to",
            vec![],
        ),
        (
            "r4_void_comp_child",
            "import type { VoidComponent } from \"solid-js\";\nconst Link: VoidComponent<{ to: string }> = (props) => <a href={props.to}>x</a>;\nexport const A = () => <Link to=\"javascript:x\">hi</Link>;\n",
            "TS2747 at the child",
            vec![],
        ),
    ] {
        add(name, text.to_owned(), tsc, reported);
    }
    // Unchecked, a `const` TypeScript would reject is folded as before (#244).
    add(
        "nocheck_const",
        "// @ts-nocheck\nimport type { SafeUrl } from \"./urls\";\nconst U: SafeUrl = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n".to_owned(),
        "none (unchecked)",
        vec![RUNS],
    );
    for (name, text, tsc, reported) in [
        // A type written in a comment, or nested in the element's value (#244): TypeScript's error
        // starts outside the declarator, or under a code other than TS2322 inside the attribute.
        // The `tsc` column: `typescript@7.0.2`, the same options (line, column).
        (
            "r2_jsdoc_satisfies_const.jsx",
            "/** @typedef {`https://${string}`} SafeUrl */\n/** @satisfies {SafeUrl} */\nconst U = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n",
            "TS1360 at the @satisfies tag (2,6), before the const",
            vec![],
        ),
        (
            "r2_jsdoc_satisfies_alone.jsx",
            "/** @satisfies {SafeUrl} */\nconst U = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n/** @typedef {`https://${string}`} SafeUrl */\n",
            "TS1360 at the @satisfies tag (1,6), before the const",
            vec![],
        ),
        (
            "r2_template_satisfies",
            "import type { SafeUrl } from \"./urls\";\nexport const v = () => <a href={`${\"javascript:x\" satisfies SafeUrl}`}>x</a>;\n",
            "TS1360 at the type (2,51), in a template",
            vec![],
        ),
        (
            "r2_plus_satisfies",
            "import type { SafeUrl } from \"./urls\";\nexport const v = () => <a href={\"\" + (\"javascript:x\" satisfies SafeUrl)}>x</a>;\n",
            "TS1360 at the type (2,54), in a `+`",
            vec![],
        ),
        (
            "r2_jsdoc_paren.jsx",
            "/** @typedef {`https://${string}`} SafeUrl */\nexport const v = () => <a href={/** @satisfies {SafeUrl} */ (\"javascript:x\")}>x</a>;\n",
            "TS1360 at the @satisfies tag (2,38)",
            vec![],
        ),
        (
            "r2_jsdoc_paren_template.jsx",
            "/** @typedef {`https://${string}`} SafeUrl */\nexport const v = () => <a href={`${/** @satisfies {SafeUrl} */ (\"javascript:x\")}`}>x</a>;\n",
            "TS1360 at the @satisfies tag (2,41)",
            vec![],
        ),
        // The self-review's shapes: a comment before or inside the declaration, a directive.
        (
            "r2_jsdoc_type_init.jsx",
            "const U = /** @type {SafeUrl} */ (\"javascript:x\");\nexport const v = () => <a href={U}>x</a>;\n/** @typedef {`https://${string}`} SafeUrl */\n",
            "none (a JSDoc cast)",
            vec![],
        ),
        (
            "r2_jsdoc_on_export.jsx",
            "/** @typedef {`https://${string}`} SafeUrl */\n/** @satisfies {SafeUrl} */\nexport const U = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n",
            "TS1360 at the @satisfies tag (2,6), before the export",
            vec![],
        ),
        (
            "r2_jsdoc_type_let.jsx",
            "/** @typedef {`https://${string}`} SafeUrl */\n/** @type {SafeUrl} */\nlet U = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n",
            "TS2322 at U (3,5)",
            vec![],
        ),
        (
            "r2_jsdoc_second_declarator.jsx",
            "const A = 1, /** @type {SafeUrl} */ U = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\nvoid A;\n/** @typedef {`https://${string}`} SafeUrl */\n",
            "TS2322 at U (1,37)",
            vec![],
        ),
        (
            "r2_jsdoc_after_export.jsx",
            "export /** @satisfies {SafeUrl} */ const U = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n/** @typedef {`https://${string}`} SafeUrl */\n",
            "none",
            vec![],
        ),
        (
            "r2_trailing_jsdoc.jsx",
            "const U = \"javascript:x\"; /** @satisfies {SafeUrl} */\nexport const v = () => <a href={U}>x</a>;\n/** @typedef {`https://${string}`} SafeUrl */\n",
            "none (a comment after `;` on its line is that statement's trailing one)",
            vec![RUNS],
        ),
        (
            "r2_expect_error_rejected",
            "import type { SafeUrl } from \"./urls\";\n// @ts-expect-error\nconst U: SafeUrl = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n",
            "none (TS2322 at U suppressed)",
            vec![],
        ),
        (
            "r2_expect_error_unused",
            "// @ts-expect-error\nconst U = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n",
            "TS2578 at the directive (1,1)",
            vec![],
        ),
        (
            "r2_plain_comment",
            "// the link\nconst U = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n",
            "none",
            vec![],
        ),
        (
            "r2_comment_in_element",
            "export const v = () => <a href={/* the link */ \"javascript:x\"}>x</a>;\n",
            "none",
            vec![RUNS],
        ),
        (
            "r2_non_null_nested",
            "export const v = (u: string | undefined) => <a href={`javascript:${u!}`}>x</a>;\n",
            "none",
            vec![RUNS],
        ),
        (
            "r2_jsdoc_before_attribute.jsx",
            "export const v = () => <a /** @satisfies {SafeUrl} */ href=\"javascript:x\">x</a>;\n/** @typedef {`https://${string}`} SafeUrl */\n",
            "none (no JSDoc on an attribute)",
            vec![RUNS],
        ),
        // Controls: no comment, no wrapper: the rule's.
        (
            "r2_const_plain.jsx",
            "const U = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n",
            "none",
            vec![RUNS],
        ),
        (
            "r2_template_plain",
            "export const v = () => <a href={`${\"javascript:\"}x`}>x</a>;\n",
            "none",
            vec![RUNS],
        ),
        (
            "r2_template_plain.jsx",
            "export const v = () => <a href={`${\"javascript:\"}x`}>x</a>;\n",
            "none",
            vec![RUNS],
        ),
        (
            "r2_trailing_line_comment",
            "const U = \"javascript:x\"; // the link\nexport const v = () => <a href={U}>x</a>;\n",
            "none",
            vec![RUNS],
        ),
        (
            "r2_comment_elsewhere",
            "// the module\n\nexport const w = 1;\nconst U = \"javascript:x\";\nexport const v = () => <a href={U}>x</a>;\n",
            "none",
            vec![RUNS],
        ),
    ] {
        add(name, text.to_owned(), tsc, reported);
    }
    let resolver = NodeResolver::new(ResolveOptions::default());
    resolver.set_workspace(vec![root.clone()]);
    let rule = solid_check::rule("solid/jsx-no-script-url").expect("the rule");
    // A compile's own options: the marker and built-ins are attested (M4: an unattested
    // marker leaves a module with a comment where a marker is read unchecked).
    let defaults = Checks::default();
    let mut project = Project::with_checks(
        resolver,
        Checks {
            render: RenderConfig {
                generate: Known::Known(OutputMode::Dom),
                static_marker: Known::Known(defaults.static_marker.clone()),
                built_ins: Known::Known(defaults.built_ins.clone()),
                ..Checks::default_render()
            },
            rules: vec![RuleSetting::new(rule, Severity::Error)],
            project_rules: Vec::new(),
            ..Checks::default()
        },
    );
    project.update_many_owned(files);
    let mut oracle = solid_types_tsrs::oracle(root.to_string_lossy().into_owned());
    let batch = project.type_plan();
    let reply = oracle.answer(&batch);
    assert!(reply.is_ok(), "{reply:?}");
    project.apply_types(&batch, reply);
    let mut wrong = Vec::new();
    for (path, tsc, reported) in &expected {
        let file = project.graph().file(path).unwrap();
        let shown: Vec<&str> = project
            .diagnostics(file)
            .iter()
            .map(|diagnostic| kind(&diagnostic.message))
            .collect();
        if &shown != reported {
            wrong.push(format!(
                "{path}: tsc {tsc}, the rule shows {shown:?}, expected {reported:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // Every answer is TypeScript's verdict on an attribute: none unknown.
    assert_eq!(oracle.stats.unknown, 0, "{:?}", oracle.stats);
    if std::env::var_os("SOLID_KEEP_SCRATCH").is_some() {
        eprintln!("kept: {}", root.display());
        return;
    }
    let _ = std::fs::remove_dir_all(&root);
}
