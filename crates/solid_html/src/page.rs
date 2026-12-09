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
    let mut read = sources(html, false);
    let mut running = Vec::new();
    for source in sources(html, true) {
        if let Some(at) = read.iter().position(|known| *known == source) {
            read.remove(at);
            running.push(source);
        }
    }
    running
}

fn sources(html: &str, browser: bool) -> Vec<String> {
    let options = ParseOpts {
        tree_builder: TreeBuilderOpts {
            scripting_enabled: browser,
            ..TreeBuilderOpts::default()
        },
        ..ParseOpts::default()
    };
    let dom = parse_document(RcDom::default(), options).one(html);
    let mut sources = Vec::new();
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
            if name.ns == html5ever::ns!(html) && &*name.local == "script" {
                let attrs = attrs.borrow();
                let attribute = |wanted: &str| {
                    attrs
                        .iter()
                        .find(|attr| &*attr.name.local == wanted && attr.name.ns.is_empty())
                        .map(|attr| attr.value.to_string())
                };
                if attribute("type").as_deref() == Some("module")
                    && attribute("vite-ignore").is_none()
                    && let Some(source) = attribute("src")
                {
                    sources.push(source);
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
    sources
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
}
