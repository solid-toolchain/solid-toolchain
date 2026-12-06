//! The rule lists in the docs and READMEs, generated from the registry and each rule's own
//! listing (`docs/rules/listing/<id>.md`): this test fails when a committed list is stale.
//!
//! Regenerate every list (a new rule, a changed listing, or a merge conflict inside a generated
//! region, which regeneration overwrites):
//!
//! ```sh
//! SOLID_UPDATE_RULE_LISTS=1 cargo test -p solid_project --test rule_lists
//! ```
//!
//! A region is the lines between `rule-list:<name> begin` and `rule-list:<name> end` (an HTML
//! comment in Markdown, a line comment in TypeScript). What it holds:
//!
//! - ids only, from the registry: the compiler's rules (`solid_check::RULES`, what
//!   `checkRules()` lists) in `packages/vite-plugin/README.md`, `packages/vscode-solid/README.md`
//!   and `packages/compiler/types.d.ts`;
//! - each rule's listing sections, in id order (case-insensitive): the tables of
//!   `crates/solid_check/README.md` and `packages/compiler/README.md`, ARCHITECTURE.md D6's
//!   bullets, the rule map of `docs/lint-design.md` (with the `v2-strict` level from the rule's
//!   own preset metadata), the index of `docs/real-apps/lint-comparison.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use solid_project::config::{Level, rule_ids};
use solid_project::presets::{PLUGIN_RULES, Preset};

const COMMAND: &str = "SOLID_UPDATE_RULE_LISTS=1 cargo test -p solid_project --test rule_lists";

/// Every section a listing may hold.
const SECTIONS: [&str; 9] = [
    "check-readme",
    "check-readme-decisions",
    "check-readme-facts",
    "compiler-readme",
    "architecture",
    "lint-design-level",
    "lint-design-status",
    "lint-design-plan",
    "lint-comparison",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Ids in the docs' order: case-insensitive (`prefer-onSettled-…` after `prefer-for`).
fn sorted<'a>(ids: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut ids: Vec<&str> = ids
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    ids.sort_by_key(|id| (id.to_lowercase(), *id));
    ids
}

/// A listing's sections, by name (text without the blank lines around it).
fn parse(path: &Path) -> BTreeMap<String, String> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut sections = BTreeMap::new();
    let mut current: Option<(String, Vec<&str>)> = None;
    let mut finish = |current: Option<(String, Vec<&str>)>| {
        if let Some((name, lines)) = current {
            let body = lines.join("\n").trim_matches('\n').to_owned();
            assert!(
                SECTIONS.contains(&name.as_str()),
                "{}: unknown section `{name}` (one of {SECTIONS:?})",
                path.display()
            );
            assert!(
                !body.is_empty(),
                "{}: empty section `{name}`",
                path.display()
            );
            assert!(
                sections.insert(name.clone(), body).is_none(),
                "{}: section `{name}` twice",
                path.display()
            );
        }
    };
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("## ") {
            finish(current.take());
            current = Some((name.trim().to_owned(), Vec::new()));
        } else if let Some((_, lines)) = current.as_mut() {
            lines.push(line);
        }
    }
    finish(current);
    sections
}

struct Listings {
    /// By id without `solid/`.
    rules: BTreeMap<String, BTreeMap<String, String>>,
    /// `_all.md`: rows for every rule.
    all: BTreeMap<String, String>,
}

impl Listings {
    fn load() -> Self {
        let directory = root().join("docs/rules/listing");
        let mut rules = BTreeMap::new();
        let mut all = BTreeMap::new();
        for entry in std::fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
            if path.extension().is_none_or(|extension| extension != "md") {
                continue;
            }
            if name == "_all" {
                all = parse(&path);
            } else {
                rules.insert(name, parse(&path));
            }
        }
        Listings { rules, all }
    }

    /// The section of rule `id` (`solid/x`), checked to name the rule where a list shows it.
    fn get(&self, id: &str, section: &str) -> Option<&str> {
        let short = id.strip_prefix("solid/").unwrap();
        let text = self.rules.get(short)?.get(section)?;
        let starts: &[String] = &match section {
            "check-readme" | "compiler-readme" => vec![format!("| `{id}` |")],
            "architecture" => vec![format!("- `{id}`")],
            "check-readme-decisions" => vec![format!("| `{short}`")],
            "check-readme-facts" => vec![format!("- `{short}`:")],
            "lint-comparison" => vec![format!("- [`{short}`](../rules/{short}.md)")],
            _ => vec![],
        };
        for start in starts {
            let rows: Vec<&str> = if section == "check-readme-decisions" {
                text.lines().collect()
            } else {
                vec![text]
            };
            for row in rows {
                assert!(
                    row.starts_with(start.as_str()),
                    "docs/rules/listing/{short}.md, `{section}`: must start with {start}:\n{row}"
                );
            }
        }
        Some(text)
    }

    fn require(&self, id: &str, section: &str) -> &str {
        self.get(id, section).unwrap_or_else(|| {
            panic!(
                "docs/rules/listing/{}.md: no `## {section}` section (see docs/rules/README.md)",
                id.strip_prefix("solid/").unwrap()
            )
        })
    }
}

/// One generated region: its file, its name, its lines.
struct Region {
    file: &'static str,
    name: &'static str,
    text: String,
}

fn regions() -> Vec<Region> {
    let listings = Listings::load();
    let compiler: Vec<&str> = sorted(
        solid_project::config::rule_ids()
            .into_iter()
            .filter_map(|(id, _)| solid_check::registered(id).map(|meta| meta.check.rule())),
    );
    let registered: Vec<&str> = rule_ids().into_iter().map(|(id, _)| id).collect();
    let every = sorted(
        PLUGIN_RULES
            .iter()
            .map(|rule| rule.id)
            .chain(registered.iter().copied()),
    );
    // Every listing names a known rule.
    for short in listings.rules.keys() {
        let id = format!("solid/{short}");
        assert!(
            every.contains(&id.as_str()),
            "docs/rules/listing/{short}.md: `{id}` is neither registered nor a plugin rule"
        );
    }
    let with = |section: &str| -> Vec<String> {
        every
            .iter()
            .filter_map(|id| listings.get(id, section))
            .map(str::to_owned)
            .collect()
    };
    let lines = |header: &[&str], rows: Vec<String>| -> String {
        header
            .iter()
            .map(|line| (*line).to_owned())
            .chain(rows)
            .collect::<Vec<_>>()
            .join("\n")
    };

    let mut regions = Vec::new();
    let mut region = |file, name, text| regions.push(Region { file, name, text });

    region(
        "crates/solid_check/README.md",
        "check-rules",
        lines(
            &["| Rule | Reports | Fix |", "| --- | --- | --- |"],
            compiler
                .iter()
                .map(|id| listings.require(id, "check-readme").to_owned())
                .collect(),
        ),
    );
    let mut decisions: Vec<String> = listings
        .all
        .get("check-readme-decisions")
        .into_iter()
        .cloned()
        .collect();
    decisions.extend(with("check-readme-decisions"));
    region(
        "crates/solid_check/README.md",
        "check-decisions",
        lines(
            &[
                "| Rule | Decision | Before | After |",
                "| --- | --- | --- | --- |",
            ],
            decisions,
        ),
    );
    region(
        "crates/solid_check/README.md",
        "check-facts",
        with("check-readme-facts").join("\n"),
    );
    let filtered = compiler.iter().filter_map(|id| {
        let build = solid_check::registered(id)?
            .check
            .needs()
            .executes_build()?;
        let build = match build {
            solid_semantic::host::Build::Client => "client",
            solid_semantic::host::Build::Server => "server",
        };
        Some(format!(
            "| `{id}` | silent unless proven to run in the {build} build |"
        ))
    });
    let opt_outs = solid_check::EXECUTES_OPT_OUTS.iter().map(|(id, why)| {
        assert!(
            compiler.contains(id),
            "EXECUTES_OPT_OUTS: `{id}` is not a compiler rule"
        );
        assert!(
            solid_check::registered(id).is_some_and(|meta| meta
                .check
                .needs()
                .executes_build()
                .is_none()),
            "EXECUTES_OPT_OUTS: `{id}` filters on executes"
        );
        format!("| `{id}` | opts out: {why} |")
    });
    region(
        "crates/solid_check/README.md",
        "check-executes",
        lines(
            &["| Rule | Executes |", "| --- | --- |"],
            filtered.chain(opt_outs).collect(),
        ),
    );
    region(
        "packages/compiler/README.md",
        "compiler-rules",
        lines(
            &["| Rule | Reports |", "| --- | --- |"],
            compiler
                .iter()
                .map(|id| listings.require(id, "compiler-readme").to_owned())
                .collect(),
        ),
    );
    region(
        "ARCHITECTURE.md",
        "architecture-rules",
        compiler
            .iter()
            .map(|id| listings.require(id, "architecture"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    region(
        "docs/lint-design.md",
        "rule-map",
        lines(
            &[
                "| Plugin rule | v2-strict | solid-check | Plan |",
                "| --- | --- | --- | --- |",
            ],
            every
                .iter()
                .map(|id| {
                    let level = listings.get(id, "lint-design-level").map_or_else(
                        || match Preset::V2Strict.level(id) {
                            None => "not in a preset",
                            Some(level) => Level::name(level),
                        },
                        |level| level,
                    );
                    format!(
                        "| `{}` | {level} | {} | {} |",
                        id.strip_prefix("solid/").unwrap(),
                        listings.require(id, "lint-design-status"),
                        listings.require(id, "lint-design-plan"),
                    )
                })
                .collect(),
        ),
    );
    region(
        "docs/real-apps/lint-comparison.md",
        "rule-pages",
        with("lint-comparison").join("\n"),
    );
    let ids = |indent: &str| -> String {
        compiler
            .iter()
            .map(|id| format!("{indent}- `{id}`"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    region(
        "packages/vite-plugin/README.md",
        "compiler-rule-ids",
        ids(""),
    );
    region(
        "packages/vscode-solid/README.md",
        "compiler-rule-ids",
        ids("  "),
    );
    region(
        "packages/compiler/types.d.ts",
        "check-rule-ids",
        compiler
            .iter()
            .map(|id| format!("  | {id:?}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    regions
}

/// `text` with region `name`'s lines replaced by `body`; the markers stay as they are.
fn splice(file: &str, text: &str, name: &str, body: &str) -> String {
    let begin = format!("rule-list:{name} begin");
    let end = format!("rule-list:{name} end");
    let lines: Vec<&str> = text.split('\n').collect();
    let find = |marker: &str| {
        let found: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| line.contains(marker))
            .map(|(index, _)| index)
            .collect();
        assert!(found.len() == 1, "{file}: `{marker}` {} times", found.len());
        found[0]
    };
    let (start, stop) = (find(&begin), find(&end));
    assert!(start < stop, "{file}: `{end}` before `{begin}`");
    let mut out: Vec<&str> = lines[..=start].to_vec();
    out.extend(body.split('\n'));
    out.extend(&lines[stop..]);
    out.join("\n")
}

#[test]
fn rule_lists_are_generated() {
    let update = std::env::var_os("SOLID_UPDATE_RULE_LISTS").is_some();
    let mut files: BTreeMap<&str, (String, String)> = BTreeMap::new();
    for Region { file, name, text } in regions() {
        let (_, current) = files.entry(file).or_insert_with(|| {
            let text = std::fs::read_to_string(root().join(file)).unwrap();
            (text.clone(), text)
        });
        *current = splice(file, current, name, &text);
    }
    let mut stale = Vec::new();
    for (file, (before, after)) in &files {
        if before != after {
            if update {
                std::fs::write(root().join(file), after).unwrap();
            } else {
                stale.push(*file);
            }
        }
    }
    assert!(
        stale.is_empty(),
        "stale rule lists in {stale:?}: run `{COMMAND}`"
    );
}

/// Every listed rule says where it stands in the rule map, and every compiler rule has its
/// rows (the `regions` above panic with the file and section otherwise).
#[test]
fn every_rule_has_a_listing() {
    let listings = Listings::load();
    for (id, _) in rule_ids() {
        listings.require(id, "lint-design-status");
        listings.require(id, "lint-design-plan");
    }
    for rule in PLUGIN_RULES.iter() {
        listings.require(rule.id, "lint-design-status");
    }
}
