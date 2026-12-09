//! Fact F4 (`solid_semantic::intrinsics`), lane B part 14: an HTML `<img>`'s `src` given a
//! `javascript:` URL runs no code, in the markup, through `setAttribute` (what Solid's compiled
//! output calls for `<img src={u}>`) or through the `src` member, in any case and with the URL
//! parser's tabs and spaces. An `<iframe>` given the same URL runs it: the control that keeps
//! the page from passing because nothing could run.
//!
//! Needs a Chromium in `SOLID_EQUIV_BROWSER` (as `page_scripts`'s test).

const PAGE: &str = r#"<!doctype html><html><head><script>
window.ran = [];
window.hit = (name) => { window.ran.push(name); document.getElementById("out").textContent = window.ran.join(" "); };
</script></head><body><pre id="out"></pre>
<img id="markup" src="javascript:parent.hit('markup')">
<div id="root"></div>
<script>
const root = document.getElementById("root");
const urls = [
  ["set", "javascript:parent.hit('set')"],
  ["case", "JaVaScRiPt:parent.hit('case')"],
  ["tab", " \tjava\tscript:parent.hit('tab')"],
];
for (const [name, url] of urls) {
  const a = document.createElement("img");
  a.setAttribute("src", url);
  root.appendChild(a);
  const b = document.createElement("img");
  b.src = url.replace(name, name + "-member");
  root.appendChild(b);
}
const template = document.createElement("template");
template.innerHTML = `<img src="javascript:parent.hit('template')">`;
root.appendChild(template.content.firstChild.cloneNode(true));
const frame = document.createElement("iframe");
frame.setAttribute("src", "javascript:parent.hit('iframe')");
root.appendChild(frame);
</script></body></html>"#;

#[test]
#[ignore = "needs a Chromium in SOLID_EQUIV_BROWSER"]
fn an_image_source_runs_no_javascript_url() {
    let Ok(browser) = std::env::var("SOLID_EQUIV_BROWSER") else {
        eprintln!("image source: SOLID_EQUIV_BROWSER is not set: no browser check");
        return;
    };
    let path = std::env::temp_dir().join(format!("solid-image-source-{}.html", std::process::id()));
    std::fs::write(&path, PAGE).unwrap();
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
    // Only the iframe's URL runs.
    assert_eq!(ran, vec!["iframe"], "the browser");
}
