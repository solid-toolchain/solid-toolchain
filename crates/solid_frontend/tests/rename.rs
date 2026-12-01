//! `rename::renamable`: the `.tsrx` bindings a shorthand attribute reads whose rename stays in
//! the file, and the edits in TSRX's spelling. Each renamed file must load again.
#![cfg(feature = "tsrx")]

use oxc_allocator::Allocator;
use solid_frontend::rename::{Renamable, renamable};
use solid_frontend::{LoadOptions, load};

fn bindings(source: &str) -> Vec<Renamable> {
    let allocator = Allocator::default();
    let front = load(&allocator, "v.tsrx", source, &LoadOptions::default()).expect("loads");
    renamable(&front)
}

/// `source` with the binding named `name` renamed to `new`; the result must load as TSRX.
fn renamed(source: &str, name: &str, new: &str) -> String {
    let found = bindings(source);
    let binding = found
        .iter()
        .find(|binding| binding.name() == name)
        .unwrap_or_else(|| panic!("`{name}` is not renamable in {found:?}"));
    let mut out = source.to_owned();
    for edit in binding.edits(new).iter().rev() {
        out.replace_range(
            edit.span.start as usize..edit.span.end as usize,
            &edit.replacement,
        );
    }
    load(
        &Allocator::default(),
        "v.tsrx",
        &out,
        &LoadOptions::default(),
    )
    .unwrap_or_else(|error| panic!("the renamed file does not load: {error:?}\n{out}"));
    out
}

#[test]
fn a_local_read_by_a_shorthand_attribute() {
    let source = r#"export function View() @{
  const title = "x";
  const copy = { title };
  const { title: other } = copy;
  <div>
    <input {title} />
    <p>{title}{other}</p>
  </div>
}
"#;
    assert_eq!(
        renamed(source, "title", "label"),
        r#"export function View() @{
  const label = "x";
  const copy = { title: label };
  const { title: other } = copy;
  <div>
    <input title={label} />
    <p>{label}{other}</p>
  </div>
}
"#
    );
    // Every occurrence a cursor can start from.
    let found = bindings(source);
    assert_eq!(found.len(), 1);
    let spans: Vec<_> = found[0]
        .occurrences()
        .iter()
        .map(|occurrence| &source[occurrence.span.start as usize..occurrence.span.end as usize])
        .collect();
    assert_eq!(spans, ["title"; 4]);
    let at = source.find("{title} />").unwrap() as u32 + 1;
    assert_eq!(found[0].at(at).map(|span| span.start), Some(at));
    assert_eq!(found[0].at(0), None);
}

#[test]
fn an_import_keeps_its_imported_name() {
    let source = r#"import { total } from "./state";
import other from "./other";
export function View() @{
  <div>
    <b {total} />
    <i {other} />
    <p>{total()}</p>
  </div>
}
"#;
    let out = renamed(source, "total", "sum");
    assert!(
        out.starts_with("import { total as sum } from \"./state\";"),
        "{out}"
    );
    assert!(
        out.contains("<b total={sum} />") && out.contains("<p>{sum()}</p>"),
        "{out}"
    );
    let out = renamed(source, "other", "next");
    assert!(
        out.contains("import next from") && out.contains("<i other={next} />"),
        "{out}"
    );
}

#[test]
fn shorthand_bindings_and_destructured_parameters() {
    let source = r#"export function View({ title }: { title: string }) @{
  <input {title} />
}
"#;
    assert_eq!(
        renamed(source, "title", "label"),
        r#"export function View({ title: label }: { title: string }) @{
  <input title={label} />
}
"#
    );
}

#[test]
fn control_flow_bindings_and_copies() {
    let source = r#"export function View(props: { items: string[]; kind: string }) @{
  const kind = props.kind;
  <ul>
    @for (const item of props.items; index i) {
      <li {item}>{item}{i()}</li>
    }
    @switch (kind) {
      @case "a": {
        <b {kind} />
      }
      @default: {
        <i>{kind}</i>
      }
    }
  </ul>
}
"#;
    let out = renamed(source, "item", "entry");
    assert!(
        out.contains("@for (const entry of") && out.contains("<li item={entry}>{entry}"),
        "{out}"
    );
    let out = renamed(source, "kind", "mode");
    assert!(
        out.contains("const mode = props.kind;")
            && out.contains("@switch (mode)")
            && out.contains("<b kind={mode} />")
            && out.contains("<i>{mode}</i>"),
        "{out}"
    );
}

#[test]
fn a_dynamic_tags_closing_expression_is_renamed_too() {
    let source = r#"export function View() @{
  const tag = "b";
  <div>
    <{tag}>text</{tag}>
    <i {tag} />
  </div>
}
"#;
    let out = renamed(source, "tag", "name");
    assert!(
        out.contains("<{name}>text</{name}>") && out.contains("<i tag={name} />"),
        "{out}"
    );
}

#[test]
fn a_component_tag_and_its_closing_tag() {
    let source = r#"import { Box } from "./box";
export function View() @{
  <Box {Box}>inner</Box>
}
"#;
    let out = renamed(source, "Box", "Panel");
    assert!(
        out.contains("import { Box as Panel }") && out.contains("<Panel Box={Panel}>inner</Panel>"),
        "{out}"
    );
}

#[test]
fn what_typescript_keeps() {
    // Exported by name: renaming it renames the export, TypeScript's.
    assert!(
        bindings(
            "export const title = \"x\";\nexport function View() @{\n  <input {title} />\n}\n"
        )
        .is_empty()
    );
    assert!(bindings("const title = \"x\";\nexport { title };\nexport function View() @{\n  <input {title} />\n}\n").is_empty());
    // A global.
    assert!(bindings("export function View() @{\n  <input {title} />\n}\n").is_empty());
    // No shorthand attribute: nothing to answer.
    assert!(
        bindings(
            "export function View() @{\n  const title = \"x\";\n  <input title={title} />\n}\n"
        )
        .is_empty()
    );
    // A script.
    let allocator = Allocator::default();
    let front = load(
        &allocator,
        "v.tsx",
        "const a = 1; export const b = <i a={a} />;",
        &LoadOptions::default(),
    )
    .unwrap();
    assert!(renamable(&front).is_empty());
    // `export default` of a local keeps the export's name: the local is renamable.
    let out = renamed(
        "const title = \"x\";\nexport default title;\nexport function View() @{\n  <input {title} />\n}\n",
        "title",
        "label",
    );
    assert!(
        out.contains("export default label;") && out.contains("<input title={label} />"),
        "{out}"
    );
}
