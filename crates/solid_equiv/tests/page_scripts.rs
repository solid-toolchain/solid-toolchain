//! Review 5 of lane B, R5-B6: the module scripts of a page a browser runs
//! (`solid_html::page::running_module_script_sources`), against a Chromium's. Each script is a
//! `data:` module that records its name; the page is the shapes the function reads (a
//! template's and a noscript's script, foreign content, `nomodule`, another type).
//!
//! Needs a Chromium in `SOLID_EQUIV_BROWSER` (as `content_oracle`'s browser test).

const PAGE: &str = r#"<!doctype html><html><head>
<noscript><script type="module" src="/src/head-nos.js"></script></noscript>
<script type="module" src="/src/a.js"></script>
</head><body><pre id="out"></pre>
<div id="root"></div>
<template><div><script type="module" src="/src/t.js"></script></div></template>
<noscript><p><script type="module" src="/src/n.js"></script></p></noscript>
<svg><foreignObject><script type="module" src="/src/fo.js"></script></foreignObject></svg>
<math><mi><script type="module" src="/src/mi.js"></script></mi></math>
<script type="module" nomodule src="/src/nm.js"></script>
<script type="text/plain" src="/src/plain.js"></script>
<!-- <script type="module" src="/src/comment.js"></script> -->
<script type="module" src="/src/ok.js"></script>
</body></html>"#;

/// `/src/<name>.js` as a module recording `<name>`.
fn data_page() -> String {
    let mut page = PAGE.to_owned();
    for name in [
        "head-nos", "a", "t", "n", "fo", "mi", "nm", "plain", "comment", "ok",
    ] {
        page = page.replace(
            &format!("/src/{name}.js"),
            &format!(
                "data:text/javascript,document.getElementById('out').textContent%2B%3D'{name}%20'"
            ),
        );
    }
    page
}

#[test]
#[ignore = "needs a Chromium in SOLID_EQUIV_BROWSER"]
fn running_module_scripts_agree_with_a_browser() {
    let Ok(browser) = std::env::var("SOLID_EQUIV_BROWSER") else {
        eprintln!("page scripts: SOLID_EQUIV_BROWSER is not set: no browser check");
        return;
    };
    let page = data_page();
    let path = std::env::temp_dir().join(format!("solid-page-scripts-{}.html", std::process::id()));
    std::fs::write(&path, &page).unwrap();
    let output = std::process::Command::new(&browser)
        .args([
            "--headless",
            "--disable-gpu",
            "--no-sandbox",
            "--virtual-time-budget=2000",
            "--dump-dom",
        ])
        .arg(format!("file://{}", path.display()))
        .output()
        .unwrap_or_else(|error| panic!("{browser}: {error}"));
    let _ = std::fs::remove_file(&path);
    let dom = String::from_utf8_lossy(&output.stdout);
    let ran: Vec<String> = dom
        .split_once("<pre id=\"out\">")
        .and_then(|(_, rest)| rest.split_once("</pre>"))
        .map(|(out, _)| out.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_else(|| panic!("{browser}: no result in {dom}"));
    let named: Vec<String> = solid_html::page::running_module_script_sources(&page)
        .iter()
        .map(|source| {
            source
                .rsplit_once("%3D'")
                .and_then(|(_, rest)| rest.split_once("%20'"))
                .map(|(name, _)| name.to_owned())
                .unwrap_or_else(|| panic!("a recording module: {source}"))
        })
        .collect();
    // A template's and a noscript's script never run; an HTML script in an integration point
    // and a `nomodule` module script do.
    assert_eq!(ran, vec!["a", "fo", "mi", "nm", "ok"], "the browser");
    assert_eq!(named, ran, "the function against the browser");
}
