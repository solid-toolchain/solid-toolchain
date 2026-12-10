//! What an HTML page loads as module scripts, as Vite reads an app's `index.html`
//! ([`module_script_sources`]), and those a browser also runs
//! ([`running_module_script_sources`]): the page
//! parsed by the HTML specification's tree builder (html5ever) with scripting disabled, as
//! Vite's own parse5 parse is (so a `<noscript>`'s content is markup, and Vite hoists its
//! scripts), template contents included (Vite traverses `template.content`), and the text of
//! the raw-text and RCDATA elements (`<textarea>`, `<title>`, `<style>`, `<script>`, `<xmp>`,
//! `<iframe>`, `<noembed>`, `<noframes>`, `<plaintext>`) never markup.

use html5ever::tendril::TendrilSink;
use html5ever::tree_builder::TreeBuilderOpts;
use html5ever::{ParseOpts, parse_document};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

/// The `src` of each `<script type="module" src="…">` element of `html`, in document order:
/// the attribute values as the parser decodes them. A script with Vite's `vite-ignore`
/// attribute is left out (Vite leaves it as written, not bundled), and so is one whose `type`
/// is not exactly `module` (Vite processes those alone).
pub fn module_script_sources(html: &str) -> Vec<String> {
    sources(html, false)
}

/// The sources of [`module_script_sources`] a browser also runs (review 5 of lane B, R5-B6):
/// the page parsed with scripting enabled, as a browser that runs scripts parses it (a
/// `<noscript>`'s content is raw text, no element), template contents left out (a
/// `<template>`'s content is inert: nothing in it runs). An HTML script in an integration
/// point of foreign content (`<foreignObject>`, `<mi>`) runs, and `nomodule` does not stop a
/// module script (Chromium: `solid_equiv`'s `page_scripts`). In document order; each a source
/// Vite also reads.
pub fn running_module_script_sources(html: &str) -> Vec<String> {
    running_module_scripts(html)
        .into_iter()
        .map(|script| script.source)
        .collect()
}

/// A module script a browser runs ([`running_module_script_sources`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningScript {
    /// Its `src`, as the parser decodes it.
    pub source: String,
    /// An inline classic script before it in document order is Solid 2.0.4's hydration script
    /// ([`hydration_script`]): `_$HY` is defined when it runs (review 6 of lane B, R6-F2).
    pub hydration: bool,
}

/// [`running_module_script_sources`], each with what runs before it.
pub fn running_module_scripts(html: &str) -> Vec<RunningScript> {
    let mut read = sources(html, false);
    let mut running = Vec::new();
    for script in scan(html, true) {
        if let Some(at) = read.iter().position(|known| *known == script.source) {
            read.remove(at);
            running.push(script);
        }
    }
    running
}

/// Whether `code` (an inline script's text, its surrounding whitespace aside) is what
/// `@solidjs/web` 2.0.4's `generateHydrationScript()` writes in its `<script>` (`dist/server.js`,
/// `hydrationBootstrap`), with event names of letters alone: it defines `_$HY` (an event queue,
/// a `completed` set, a resource record behind a `Proxy` whose `set` writes the plain object it
/// wraps; no `s` ledger, so `hydrate` never waits) and adds a listener per event name to `document` that pushes events to
/// that queue. It writes no built-in, reads no global but `window._$HY`, `document` and
/// `Promise`, and compiles no code (review 6 of lane B, R6-F2).
pub fn hydration_script(code: &str) -> bool {
    const HEAD: &str = r#"window._$HY||(e=>{let t=e=>e&&e.hasAttribute&&(e.hasAttribute("_hk")?e:t(e.host&&e.host.nodeType?e.host:e.parentNode));["#;
    const TAIL: &str = r#"].forEach((o=>document.addEventListener(o,(o=>{if(!e.events)return;let n=o.composedPath&&o.composedPath()[0]||o.target,s=t(n);s&&!e.completed.has(s)&&e.events.push([s,o,n])}))))})(_$HY={events:[],completed:new WeakSet,r:new Proxy({},{set:(r,k,v)=>(v instanceof Promise&&v.catch(()=>{}),r[k]=v,!0)}),"#;
    let Some(rest) = code.trim().strip_prefix(HEAD) else {
        return false;
    };
    let Some(names_end) = rest.find(']') else {
        return false;
    };
    let names = &rest[..names_end];
    let names_ok = names.split(',').all(|name| {
        name.len() > 2
            && name.starts_with('"')
            && name.ends_with('"')
            && name[1..name.len() - 1]
                .chars()
                .all(|c| c.is_ascii_alphabetic())
    });
    let Some(rest) = rest[names_end..].strip_prefix(TAIL) else {
        return false;
    };
    names_ok && matches!(rest, "fe(){}});" | "fe(){}})")
}

fn sources(html: &str, browser: bool) -> Vec<String> {
    scan(html, browser)
        .into_iter()
        .map(|script| script.source)
        .collect()
}

fn scan(html: &str, browser: bool) -> Vec<RunningScript> {
    let options = ParseOpts {
        tree_builder: TreeBuilderOpts {
            scripting_enabled: browser,
            ..TreeBuilderOpts::default()
        },
        ..ParseOpts::default()
    };
    let dom = parse_document(RcDom::default(), options).one(html);
    let mut scripts = Vec::new();
    let mut hydration = false;
    // `dom` stays alive through the walk: dropping a node's last handle empties its subtree.
    let mut stack: Vec<Handle> = vec![dom.document.clone()];
    while let Some(node) = stack.pop() {
        if let NodeData::Element {
            name,
            attrs,
            template_contents,
            ..
        } = &node.data
        {
            let attrs = attrs.borrow();
            let attribute = |wanted: &str| {
                attrs
                    .iter()
                    .find(|attr| &*attr.name.local == wanted && attr.name.ns.is_empty())
                    .map(|attr| attr.value.to_string())
            };
            let html_element = name.ns == html5ever::ns!(html);
            if html_element && &*name.local == "script" {
                let kind = attribute("type");
                if kind.as_deref() == Some("module")
                    && attribute("vite-ignore").is_none()
                    && let Some(source) = attribute("src")
                {
                    scripts.push(RunningScript { source, hydration });
                } else if browser
                    && attribute("src").is_none()
                    && attribute("nomodule").is_none()
                    && kind.as_deref().is_none_or(|kind| {
                        matches!(
                            kind.trim().to_ascii_lowercase().as_str(),
                            "" | "text/javascript"
                        )
                    })
                    && hydration_script(&text_of(&node))
                {
                    hydration = true;
                }
            }
            if !browser && let Some(contents) = template_contents.borrow().as_ref() {
                stack.push(contents.clone());
            }
        }
        // Children in reverse, so the stack yields them in document order.
        for child in node.children.borrow().iter().rev() {
            stack.push(child.clone());
        }
    }
    scripts
}

/// What a browser does with one `<script>` element of a page ([`page_scripts`], review 10 of
/// lane B, B4 and B7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageScript {
    /// A module script (`type="module"`): by `src`, or inline (`code`).
    Module {
        source: Option<String>,
        code: String,
    },
    /// A classic script (no `type`, an empty one, or a JavaScript MIME type: HTML's
    /// "JavaScript MIME type essence match", `application/ecmascript` among them): by `src`, or
    /// inline. `nomodule` does not keep it from the walk (an older browser runs it).
    Classic {
        source: Option<String>,
        code: String,
    },
    /// An import map: it remaps the specifiers every module loads.
    ImportMap,
    /// A data block whose type is known to run nothing (`application/json`,
    /// `application/ld+json`, `text/template`, …).
    Data,
    /// Any other type, a `language` attribute, or a type with parameters: what a browser does
    /// with it is not read here.
    Unknown(String),
}

/// The JavaScript MIME type essences of the HTML standard (a classic script's `type`, compared
/// ASCII case-insensitively, its surrounding whitespace trimmed).
const JAVASCRIPT_TYPES: &[&str] = &[
    "application/ecmascript",
    "application/javascript",
    "application/x-ecmascript",
    "application/x-javascript",
    "text/ecmascript",
    "text/javascript",
    "text/javascript1.0",
    "text/javascript1.1",
    "text/javascript1.2",
    "text/javascript1.3",
    "text/javascript1.4",
    "text/javascript1.5",
    "text/jscript",
    "text/livescript",
    "text/x-ecmascript",
    "text/x-javascript",
];

/// Types a script element holds data under, which no browser runs.
const DATA_TYPES: &[&str] = &[
    "application/json",
    "application/ld+json",
    "text/template",
    "text/x-template",
    "text/html",
    "text/plain",
    "speculationrules",
];

/// Every `<script>` a browser that runs scripts meets in `html` (review 10 of lane B, B4 and
/// B7): the page parsed by the HTML standard's tree builder with scripting enabled (a comment's
/// text, a `<noscript>`'s content and every raw-text element's are no markup), template contents
/// left out (inert), in document order, each classified by its `type` ([`PageScript`]).
pub fn page_scripts(html: &str) -> Vec<PageScript> {
    let options = ParseOpts {
        tree_builder: TreeBuilderOpts {
            scripting_enabled: true,
            ..TreeBuilderOpts::default()
        },
        ..ParseOpts::default()
    };
    let dom = parse_document(RcDom::default(), options).one(html);
    let mut scripts = Vec::new();
    let mut stack: Vec<Handle> = vec![dom.document.clone()];
    while let Some(node) = stack.pop() {
        if let NodeData::Element { name, attrs, .. } = &node.data
            && &*name.local == "script"
            && (name.ns == html5ever::ns!(html) || name.ns == html5ever::ns!(svg))
        {
            let attrs = attrs.borrow();
            let attribute = |wanted: &str| {
                attrs
                    .iter()
                    .find(|attr| &*attr.name.local == wanted && attr.name.ns.is_empty())
                    .map(|attr| attr.value.to_string())
            };
            let source = attribute("src").or_else(|| {
                // An SVG script names its source by `href` (or `xlink:href`).
                (name.ns == html5ever::ns!(svg)).then(|| {
                    attrs
                        .iter()
                        .find(|attr| &*attr.name.local == "href")
                        .map(|attr| attr.value.to_string())
                })?
            });
            let code = text_of(&node);
            let kind = attribute("type");
            let language = attribute("language");
            let script = match kind.as_deref().map(|kind| {
                kind.trim_matches(|c: char| c.is_ascii_whitespace())
                    .to_ascii_lowercase()
            }) {
                None if language.is_some() => {
                    PageScript::Unknown("a `language` attribute".to_owned())
                }
                None => PageScript::Classic { source, code },
                Some(kind) if kind.is_empty() || JAVASCRIPT_TYPES.contains(&kind.as_str()) => {
                    PageScript::Classic { source, code }
                }
                Some(kind) if kind == "module" => PageScript::Module { source, code },
                Some(kind) if kind == "importmap" => PageScript::ImportMap,
                Some(kind) if DATA_TYPES.contains(&kind.as_str()) => PageScript::Data,
                Some(kind) => PageScript::Unknown(kind),
            };
            scripts.push(script);
        }
        // Children in reverse, so the stack yields them in document order; a template's
        // contents are a separate fragment, never pushed.
        for child in node.children.borrow().iter().rev() {
            stack.push(child.clone());
        }
    }
    scripts
}

/// The text of `node`'s children.
fn text_of(node: &Handle) -> String {
    node.children
        .borrow()
        .iter()
        .filter_map(|child| match &child.data {
            NodeData::Text { contents } => Some(contents.borrow().to_string()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_scripts_as_vite_reads_them() {
        let html = r#"<!doctype html><html><head>
            <!-- <script type="module" src="/src/old.js"></script> -->
            <SCRIPT TYPE="module" SRC="/src/index.js"></SCRIPT>
            <script src="/src/classic.js"></script>
            <script type="module">import "./inline.js"</script>
            <title><script type="module" src="/src/title.js"></script></title>
            <style><script type="module" src="/src/style.js"></script></style>
        </head><body>
            <template><script type="module" src="/src/tpl.js"></script></template>
            <noscript><script type="module" src="/src/nos.js"></script></noscript>
            <script type="module" vite-ignore src="/src/ign.js"></script>
            <textarea><script type="module" src="/src/txt.js"></script></textarea>
            <xmp><script type="module" src="/src/xmp.js"></script></xmp>
            <iframe><script type="module" src="/src/iframe.js"></script></iframe>
            <noembed><script type="module" src="/src/noembed.js"></script></noembed>
            <noframes><script type="module" src="/src/noframes.js"></script></noframes>
            <script type='module' src='src/rel.js?x=1&amp;y=2'></script>
            <script type="Module" src="/src/case.js"></script>
            <plaintext><script type="module" src="/src/plain.js"></script>
        </body></html>"#;
        assert_eq!(
            module_script_sources(html),
            vec![
                "/src/index.js",
                "/src/tpl.js",
                "/src/nos.js",
                "src/rel.js?x=1&y=2"
            ]
        );
        // Review 5 of lane B, R5-B6: what a browser runs (Chromium runs neither a template's
        // nor a noscript's script).
        assert_eq!(
            running_module_script_sources(html),
            vec!["/src/index.js", "src/rel.js?x=1&y=2"]
        );
    }

    #[test]
    fn running_module_scripts_r5_b6() {
        let html = r#"<!doctype html><html><head>
            <noscript><script type="module" src="/src/head-nos.js"></script></noscript>
            <script type="module" src="/src/a.js"></script>
        </head><body>
            <div id="root"></div>
            <template><div><script type="module" src="/src/t.js"></script></div></template>
            <noscript><p><script type="module" src="/src/n.js"></script></p></noscript>
            <svg><foreignObject><script type="module" src="/src/fo.js"></script></foreignObject></svg>
            <math><mi><script type="module" src="/src/mi.js"></script></mi></math>
            <script type="module" nomodule src="/src/nm.js"></script>
            <script type="text/plain" src="/src/plain.js"></script>
            <script type="module" src="/src/ok.js"></script>
        </body></html>"#;
        assert_eq!(
            running_module_script_sources(html),
            vec![
                "/src/a.js",
                "/src/fo.js",
                "/src/mi.js",
                "/src/nm.js",
                "/src/ok.js"
            ]
        );
    }

    /// Review 6 of lane B, R6-F2: Solid's hydration script before the entry defines `_$HY`.
    #[test]
    fn the_hydration_script_before_an_entry_r6_f2() {
        let bootstrap = r#"window._$HY||(e=>{let t=e=>e&&e.hasAttribute&&(e.hasAttribute("_hk")?e:t(e.host&&e.host.nodeType?e.host:e.parentNode));["click","input"].forEach((o=>document.addEventListener(o,(o=>{if(!e.events)return;let n=o.composedPath&&o.composedPath()[0]||o.target,s=t(n);s&&!e.completed.has(s)&&e.events.push([s,o,n])}))))})(_$HY={events:[],completed:new WeakSet,r:new Proxy({},{set:(r,k,v)=>(v instanceof Promise&&v.catch(()=>{}),r[k]=v,!0)}),fe(){}});"#;
        assert!(hydration_script(bootstrap));
        // The streaming ledger's variant (`s:{}`: `hydrate` may wait for `DOMContentLoaded`) is
        // not `generateHydrationScript`'s.
        assert!(!hydration_script(
            &bootstrap.replace("fe(){}", "s:{},fe(){}")
        ));
        assert!(hydration_script(
            &bootstrap.replace(r#""click","input""#, r#""click""#)
        ));
        assert!(!hydration_script(
            &bootstrap.replace(r#""click""#, r#""cl"+"ick""#)
        ));
        assert!(!hydration_script(
            &bootstrap.replace("e.events.push", "Object.prototype.x=e.events.push")
        ));
        assert!(!hydration_script(&format!(
            "{bootstrap}Object.prototype.x=1;"
        )));
        let html = |before: &str, after: &str| {
            format!(
                r#"<!doctype html><html><head>{before}</head><body><script type="module" src="/a.js"></script>{after}<script type="module" src="/b.js"></script></body></html>"#
            )
        };
        let script = format!("<script>{bootstrap}</script>");
        let hydrated = |html: &str| -> Vec<bool> {
            running_module_scripts(html)
                .into_iter()
                .map(|script| script.hydration)
                .collect()
        };
        assert_eq!(hydrated(&html(&script, "")), [true, true]);
        assert_eq!(hydrated(&html("", &script)), [false, true]);
        assert_eq!(hydrated(&html("", "")), [false, false]);
        // Not run: a `nomodule` classic script, another type, a template's, a noscript's.
        for wrapped in [
            format!("<script nomodule>{bootstrap}</script>"),
            format!("<script type=\"text/plain\">{bootstrap}</script>"),
            format!("<template><script>{bootstrap}</script></template>"),
            format!("<noscript><script>{bootstrap}</script></noscript>"),
        ] {
            assert_eq!(hydrated(&html(&wrapped, "")), [false, false], "{wrapped}");
        }
    }
}
