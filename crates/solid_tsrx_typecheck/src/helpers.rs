//! The Solid components the projection generates (`<For>` for `@for`, `<Show>` for `@if`, …)
//! under collision-free `__tsrx_*` aliases, and the imports that bind them.
//!
//! The projector writes the aliases itself and splices the imports in once it knows which
//! helpers it used, so the projected text is already the virtual TSX: no reparse, rename and
//! reprint (`docs/typecheck-design.md` §3.3). Each import specifier is an atom standing for its
//! helper's first use, so an unresolvable `solid-js` is reported on authored syntax.

use solid_tsrx::tape::Node;

use crate::ProjectionMap;

/// A helper the projection may generate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Helper {
    For,
    Show,
    Switch,
    Match,
    Errored,
    Loading,
    Dynamic,
}

/// `(helper, imported name, module, alias prefix)`, in import order.
const HELPERS: [(Helper, &str, &str, &str); 7] = [
    (Helper::For, "For", "solid-js", "__tsrx_For"),
    (Helper::Show, "Show", "solid-js", "__tsrx_Show"),
    (Helper::Switch, "Switch", "solid-js", "__tsrx_Switch"),
    (Helper::Match, "Match", "solid-js", "__tsrx_Match"),
    (Helper::Errored, "Errored", "solid-js", "__tsrx_Errored"),
    (Helper::Loading, "Loading", "solid-js", "__tsrx_Loading"),
    (Helper::Dynamic, "Dynamic", "@solidjs/web", "__tsrx_Dynamic"),
];

/// The modules, in the order their imports are written.
const MODULES: [&str; 2] = ["solid-js", "@solidjs/web"];

pub(crate) struct Helpers {
    aliases: [String; 7],
    /// The authored range of each helper's first use, `None` while unused.
    first_use: [Option<(u32, u32)>; 7],
}

impl Helpers {
    /// Allocates `__tsrx_<Name><n>` with the smallest `n` whose text occurs nowhere in `source`,
    /// so no authored binding, reference or string can collide (a superset of the identifiers).
    pub fn new(source: &str) -> Self {
        let scan = source.contains("__tsrx_");
        let aliases = HELPERS.map(|(_, _, _, prefix)| {
            let mut index = 0u32;
            loop {
                let name = format!("{prefix}{index}");
                if !scan || !contains_name(source, &name) {
                    return name;
                }
                index += 1;
            }
        });
        Self {
            aliases,
            first_use: [None; 7],
        }
    }

    /// The helper's alias; records `target` as its first use.
    pub fn use_(&mut self, helper: Helper, target: (u32, u32)) -> &str {
        let index = helper as usize;
        self.first_use[index].get_or_insert(target);
        &self.aliases[index]
    }

    /// Writes `import { For as __tsrx_For0, … } from "solid-js";` (then `@solidjs/web`) for the
    /// used helpers at projected offset `at` (on a new line when `after_directive`), moving the
    /// map's segments after it. Each specifier is an atom for its helper's first use; the rest
    /// of an import for its first specifier's.
    pub fn insert_imports(
        &self,
        out: &mut String,
        map: &mut ProjectionMap,
        (at, after_directive): (u32, bool),
    ) {
        if self.first_use.iter().all(Option::is_none) {
            return;
        }
        let mut header = String::new();
        let mut atoms: Vec<(u32, u32, (u32, u32))> = Vec::new();
        if after_directive {
            header.push('\n');
        }
        for module in MODULES {
            let used = HELPERS
                .iter()
                .enumerate()
                .filter(|(_, (_, _, helper_module, _))| *helper_module == module)
                .filter_map(|(index, (_, name, _, _))| {
                    self.first_use[index].map(|target| (*name, &self.aliases[index], target))
                })
                .collect::<Vec<_>>();
            let Some((_, _, first)) = used.first() else {
                continue;
            };
            let mut atom = |header: &mut String, text: &str, target| {
                let start = header.len() as u32;
                header.push_str(text);
                atoms.push((start, header.len() as u32, target));
            };
            atom(&mut header, "import { ", *first);
            for (index, (name, alias, target)) in used.iter().enumerate() {
                if index > 0 {
                    atom(&mut header, ", ", *first);
                }
                atom(&mut header, &format!("{name} as {alias}"), *target);
            }
            atom(&mut header, &format!(" }} from \"{module}\";"), *first);
            header.push('\n');
        }
        map.insert(at, header.len() as u32);
        for (start, end, target) in atoms {
            map.record_atom(at + start, at + end, target, false);
        }
        out.insert_str(at as usize, &header);
    }
}

/// Whether `name` occurs in `source` as a whole identifier-ish word (not as a prefix of a longer
/// name: `__tsrx_For1` does not block `__tsrx_For1` when only `__tsrx_For10` is present).
fn contains_name(source: &str, name: &str) -> bool {
    let is_part = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$';
    source.match_indices(name).any(|(start, _)| {
        let before = source.as_bytes()[..start].last().copied();
        let after = source.as_bytes().get(start + name.len()).copied();
        !before.is_some_and(is_part) && !after.is_some_and(is_part)
    })
}

/// Where the helper imports go in the projected text: at the first statement that is not a
/// directive (or after the last directive, which then needs a line break). Everything before it
/// (a byte-order mark, a hashbang, the directive prologue, the file's leading comments with
/// their `@jsxImportSource`-style pragmas) projects verbatim at its authored offset and stays
/// first, so the prologue and the pragmas keep working.
pub(crate) fn import_offset(source: &str, root: Node<'_>) -> (u32, bool) {
    let mut after_directives = None;
    for statement in root.list_field("body").flatten() {
        let Some((start, end)) = statement.span() else {
            continue;
        };
        if statement.ty() == "ExpressionStatement" && statement.str_field("directive").is_some() {
            after_directives = Some(end);
            continue;
        }
        return (start, false);
    }
    match after_directives {
        Some(end) => (end, true),
        None => (source.len() as u32, !source.is_empty()),
    }
}
