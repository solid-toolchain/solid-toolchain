//! What an HTML page loads as module scripts, as Vite reads an app's `index.html`: the page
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
    let options = ParseOpts {
        tree_builder: TreeBuilderOpts {
            scripting_enabled: false,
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
            if let Some(contents) = template_contents.borrow().as_ref() {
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
    }
}
