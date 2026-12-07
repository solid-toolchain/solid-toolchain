//! Per-module summaries with a hash (ARCHITECTURE.md D8).
//!
//! A [`Summary`] is what another module can know about a module without reading its body: each
//! export, what kind of thing it is ([`ExportKind`]: a component, a signal, a store, a server
//! function, ...), the re-exports it forwards from other modules (recorded by specifier, not
//! resolved: [`Binding::ReExport`], [`Summary::stars`]), the exported constants an importer may
//! read as known ([`Summary::constant`], [`constants`]), and whether the whole module is a
//! `"use server"` module, and the props each exported component inserts in place
//! ([`Summary::in_place`], [`in_place`]). [`summarize`] builds it from the module's syntax and the compiler's
//! public facts (D4's [`solid_compile::analyze`]); the project host (`solid_project`) stores one
//! per file, resolves re-exports through its module graph, and uses [`Summary::hash`] as the
//! early cutoff of an edit: importers of a module whose summary hash did not change are not
//! rechecked.
//!
//! # Position-free
//!
//! A summary holds names, specifiers and kinds, never a span, and its entries are sorted, so an
//! edit that keeps every export and its kind (a body edit, a comment, reordered statements)
//! keeps the summary and its hash.
//!
//! # Format and versioning
//!
//! [`Summary::encode`] writes a small line-oriented text (the canonical form the hash is taken
//! of); [`Summary::decode`] reads it back. See [`format`] for the grammar. [`FORMAT_VERSION`] is
//! `major.minor`: within a major the format only grows (a new line tag, a new kind name), each
//! growth bumping the minor, and a reader skips line tags it does not know and reads a kind name
//! it does not know as [`ExportKind::Unknown`]. A removal or a changed meaning bumps the major,
//! and a reader refuses a newer major ([`DecodeError::NewerMajor`]). A change of the
//! classification rules (a kind decided differently for the same source) is not a format change,
//! but it bumps the minor too, so that every stored hash is invalidated with it.

mod classify;
pub mod constants;
pub mod format;
pub mod in_place;
pub mod shape;

pub use classify::{
    analysis_options, summarize, summarize_checked, summarize_parsed, wants_analysis,
};
pub use constants::Constant;
pub use format::DecodeError;

/// The summary format's version, `major.minor` (see the crate documentation for the rules).
pub const FORMAT_VERSION: &str = "1.6";
pub const FORMAT_MAJOR: u32 = 1;
pub const FORMAT_MINOR: u32 = 6;

/// What an export is, as far as another module needs to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum ExportKind {
    /// A component: what the refresh pass registers (a capitalized, sync, non-generator
    /// function or arrow with at most one parameter; a call-shaped declarator rendered as a JSX
    /// tag in its module or marked `@refresh component`), a `lazy()` component, an anonymous
    /// default-exported function of that shape holding JSX, or any binding the module itself
    /// renders as a component tag.
    Component,
    /// A `createContext()` result.
    Context,
    /// A signal: an accessor or a signal tuple (`createSignal`, `createMemo`, `createAsync`,
    /// `createResource`, ... or the accessor destructured from one; the result of calling a
    /// module-local [`ExportKind::SignalFunction`]).
    Signal,
    /// A function that returns a signal or an accessor (alone, in an array or in an object):
    /// a custom primitive such as `useCounter`.
    SignalFunction,
    /// A store (`createStore`, `createMutable`, `createProjection`, ... or the store
    /// destructured from one).
    Store,
    /// A function that returns a store.
    StoreFunction,
    /// A `"use server"` function: its body starts with the directive, or the module does.
    ServerFunction,
    /// Any other function (a setter destructured from a signal or a store included).
    Function,
    /// Any other value whose kind the syntax settles: a literal, an object, an array, a class,
    /// an enum.
    Value,
    /// A type only (`type`, `interface`, `export type { … }`): erased from the output.
    Type,
    /// A value the module's own syntax does not settle: the result of an unknown call, a member
    /// read, a binding with no declaration in the module.
    Unknown,
}

impl ExportKind {
    pub const ALL: [ExportKind; 11] = [
        ExportKind::Component,
        ExportKind::Context,
        ExportKind::Signal,
        ExportKind::SignalFunction,
        ExportKind::Store,
        ExportKind::StoreFunction,
        ExportKind::ServerFunction,
        ExportKind::Function,
        ExportKind::Value,
        ExportKind::Type,
        ExportKind::Unknown,
    ];

    /// The kind's name in the format.
    pub fn as_str(self) -> &'static str {
        match self {
            ExportKind::Component => "component",
            ExportKind::Context => "context",
            ExportKind::Signal => "signal",
            ExportKind::SignalFunction => "signal-function",
            ExportKind::Store => "store",
            ExportKind::StoreFunction => "store-function",
            ExportKind::ServerFunction => "server-function",
            ExportKind::Function => "function",
            ExportKind::Value => "value",
            ExportKind::Type => "type",
            ExportKind::Unknown => "unknown",
        }
    }

    /// The kind a name stands for; an unknown name (a newer minor's) is [`ExportKind::Unknown`].
    pub fn from_name(name: &str) -> ExportKind {
        ExportKind::ALL
            .into_iter()
            .find(|kind| kind.as_str() == name)
            .unwrap_or(ExportKind::Unknown)
    }
}

/// What a re-export takes from the module it names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Imported {
    /// One export, by its exported name (`"default"` for the default export).
    Name(String),
    /// The module namespace object (`export * as ns from`, `import * as ns; export { ns }`).
    Namespace,
}

/// Where an export's value comes from.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Binding {
    /// Declared in this module.
    Local(ExportKind),
    /// Forwarded from another module, by specifier as written (`export { a } from "./a"`, or
    /// `import { a } from "./a"; export { a }`). The project host resolves it through its graph.
    ReExport {
        specifier: String,
        imported: Imported,
    },
}

/// One export of a module.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Export {
    /// The exported name (`"default"` for the default export).
    pub name: String,
    pub binding: Binding,
}

/// A module's summary: its exports by name, its `export *` specifiers, and whether it is a
/// `"use server"` module. Canonical (exports sorted by name, one per name; stars sorted,
/// without repeats), so two summaries are equal exactly when their encodings and hashes are.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Summary {
    server: bool,
    exports: Vec<Export>,
    stars: Vec<String>,
    /// The declared exports whose type is their declaration's own ([`Summary::plain`]), sorted.
    plain: Vec<String>,
    /// The exported constants ([`Summary::constant`]), sorted by name.
    constants: Vec<(String, Constant)>,
    /// The props each exported component inserts in place ([`Summary::in_place`]), sorted by
    /// name, each with its props sorted.
    in_place: Vec<(String, Vec<String>)>,
    /// What an importer's read of a binding rests on ([`shape`]): [`Summary::esm`],
    /// [`Summary::hidden`], [`Summary::snapshot_default`], [`Summary::hoisted`].
    esm: bool,
    hidden: bool,
    snapshot_default: bool,
    /// Sorted.
    hoisted: Vec<String>,
    /// Ruling UC's exported context hooks ([`Summary::hooks`]), one per hook and context it
    /// reads, sorted.
    hooks: Vec<Hook>,
    /// Ruling UC's provider tags ([`Summary::providers`]), sorted.
    providers: Vec<Provider>,
    hash: u64,
}

/// An exported context hook of ruling UC and one context it reads
/// ([`solid_semantic::hooks::context_hooks`]): its call, in a component's render path beneath
/// a provider of each of its contexts, completes.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Hook {
    /// The hook's export name.
    pub name: String,
    /// The context's own name in the module.
    pub context: String,
    /// The names the module exports the context under, sorted.
    pub exported: Vec<String>,
}

pub use solid_semantic::hooks::Provider;

/// What a summary proves of one declared export, as an importer asks it ([`Summary::fact`]):
/// an exported constant, or the props an exported component inserts in place. An export is
/// never both (a constant is a primitive, a component a function).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Fact {
    Constant(Constant),
    /// [`Summary::in_place`]: the props, sorted.
    InPlace(Vec<String>),
    /// `isServer` of `@solidjs/web`, re-exported as it is through named re-exports: never a
    /// summary's own line (a project host's query finds it along the re-export chain), `false`
    /// in the client build and `true` in the server build.
    IsServer,
    /// The import's binding, an importer's question about it being initialized (research F1,
    /// never a summary's own line): it resolves, through ES modules alone, to a function
    /// declaration ([`Summary::hoisted`]), initialized when its module is instantiated, before
    /// any module of the graph runs (`solid_project::query::ConstantQuery::initialized`).
    Hoisted,
    /// The same question: it resolves, through ES modules alone, to a binding of a module that
    /// finishes running before any code of the importer can run (the importer is in no import
    /// cycle, over a graph the host proves complete), under a loader that never hands out a
    /// module whose evaluation failed (a premise the importer's checks add: Vite attested).
    Evaluated,
    /// Ruling UC, an importer's question about a plain call with no argument of the import
    /// (never a summary's own line): it resolves, through ES modules alone, to an exported
    /// context hook ([`Summary::hooks`]) of a module that finishes running before any code of
    /// the importer (as [`Fact::Evaluated`]), whose resolver proves Solid's identity, and a
    /// provider of each context it reads is rendered somewhere in the project
    /// (`solid_project::query::ConstantQuery::provided_hook`).
    Hook,
}

impl Fact {
    /// A text [`Fact::decode`] reads back: [`Constant::encode`]'s, `isserver`, `hoisted`,
    /// `evaluated`, or `inplace` and
    /// each prop after a NUL (no prop holds one: a JSX attribute name).
    pub fn encode(&self) -> String {
        match self {
            Fact::Constant(constant) => constant.encode(),
            Fact::IsServer => "isserver".to_owned(),
            Fact::Hoisted => "hoisted".to_owned(),
            Fact::Evaluated => "evaluated".to_owned(),
            Fact::Hook => "hook".to_owned(),
            Fact::InPlace(keys) => {
                let mut out = String::from("inplace");
                for key in keys {
                    out.push('\0');
                    out.push_str(key);
                }
                out
            }
        }
    }

    /// What [`Fact::encode`] wrote; `None` for any other text.
    pub fn decode(text: &str) -> Option<Fact> {
        match text {
            "isserver" => return Some(Fact::IsServer),
            "hoisted" => return Some(Fact::Hoisted),
            "evaluated" => return Some(Fact::Evaluated),
            "hook" => return Some(Fact::Hook),
            _ => {}
        }
        match text.strip_prefix("inplace") {
            Some(keys) if keys.is_empty() || keys.starts_with('\0') => Some(Fact::InPlace(
                keys.split('\0').skip(1).map(str::to_owned).collect(),
            )),
            _ => Constant::decode(text).map(Fact::Constant),
        }
    }

    /// The constant, when it is one.
    pub fn constant(&self) -> Option<&Constant> {
        match self {
            Fact::Constant(constant) => Some(constant),
            Fact::InPlace(_) | Fact::IsServer | Fact::Hoisted | Fact::Evaluated | Fact::Hook => {
                None
            }
        }
    }
}

impl Summary {
    /// A summary of these exports (a later export of a name replaces an earlier one) and
    /// `export *` specifiers.
    pub fn new(server: bool, exports: Vec<Export>, mut stars: Vec<String>) -> Summary {
        let mut exports = exports;
        // Stable sort, then keep the last of each name.
        exports.sort_by(|a, b| a.name.cmp(&b.name));
        let mut kept: Vec<Export> = Vec::with_capacity(exports.len());
        for export in exports {
            match kept.last_mut() {
                Some(last) if last.name == export.name => *last = export,
                _ => kept.push(export),
            }
        }
        stars.sort_unstable();
        stars.dedup();
        let mut summary = Summary {
            server,
            exports: kept,
            stars,
            plain: Vec::new(),
            constants: Vec::new(),
            in_place: Vec::new(),
            esm: false,
            hidden: false,
            snapshot_default: false,
            hoisted: Vec::new(),
            hooks: Vec::new(),
            providers: Vec::new(),
            hash: 0,
        };
        summary.hash = fnv1a64(summary.encode().as_bytes());
        summary
    }

    /// The summary with `names` marked plain ([`Summary::plain`]); a name that is no declared
    /// export (a re-export, a type, or no export) is left out.
    pub fn with_plain(mut self, names: impl IntoIterator<Item = String>) -> Summary {
        let mut plain: Vec<String> = names
            .into_iter()
            .filter(|name| {
                self.export(name).is_some_and(|export| {
                    matches!(export.binding, Binding::Local(kind) if kind != ExportKind::Type)
                })
            })
            .collect();
        plain.sort_unstable();
        plain.dedup();
        self.plain = plain;
        self.hash = fnv1a64(self.encode().as_bytes());
        self
    }

    /// The summary with the module's shape ([`shape::Shape`]); a hoisted name that is no declared
    /// value export is left out. Called before [`Summary::with_constants`] (whose lines end the
    /// encoding).
    pub fn with_shape(mut self, shape: shape::Shape) -> Summary {
        let mut hoisted: Vec<String> = shape
            .hoisted
            .into_iter()
            .filter(|name| {
                self.export(name).is_some_and(|export| {
                    matches!(export.binding, Binding::Local(kind) if kind != ExportKind::Type)
                })
            })
            .collect();
        hoisted.sort_unstable();
        hoisted.dedup();
        let fresh = !self.esm
            && !self.hidden
            && !self.snapshot_default
            && self.hoisted.is_empty()
            && self.constants.is_empty()
            && self.in_place.is_empty();
        self.esm = shape.esm;
        self.hidden = shape.hidden;
        self.snapshot_default = shape.snapshot_default;
        self.hoisted = hoisted;
        if fresh {
            // The shape's lines end the encoding (no `const` or `inplace` line yet), and
            // FNV-1a's state is its hash: the hash goes on over them alone.
            let mut lines = String::new();
            self.encode_shape(&mut lines);
            self.hash = fnv1a64_from(self.hash, lines.as_bytes());
        } else {
            self.hash = fnv1a64(self.encode().as_bytes());
        }
        debug_assert_eq!(self.hash, fnv1a64(self.encode().as_bytes()));
        self
    }

    /// Whether every host compiles the module as an ES module ([`shape`]): an importer's read of
    /// its export reads the binding.
    pub fn esm(&self) -> bool {
        self.esm
    }

    /// Whether the module may load a module its import list does not name ([`shape`]).
    pub fn hidden(&self) -> bool {
        self.hidden
    }

    /// Whether the default export is `export default <expression>` ([`shape`]): its binding is
    /// set when that statement runs, whatever the summary records it as.
    pub fn snapshot_default(&self) -> bool {
        self.snapshot_default
    }

    /// Whether the declared export `name` is bound to a function declaration with a body
    /// ([`shape`]): initialized when the module is instantiated.
    pub fn hoisted(&self, name: &str) -> bool {
        self.hoisted
            .binary_search_by(|hoisted| hoisted.as_str().cmp(name))
            .is_ok()
    }

    /// The summary with `constants` ([`Summary::constant`]); a name that is no declared value
    /// export (a re-export, a type, or no export) is left out, and so is a repeated name.
    pub fn with_constants(
        mut self,
        constants: impl IntoIterator<Item = (String, Constant)>,
    ) -> Summary {
        let mut constants: Vec<(String, Constant)> = constants
            .into_iter()
            .filter(|(name, _)| {
                self.export(name).is_some_and(|export| {
                    matches!(export.binding, Binding::Local(kind) if kind != ExportKind::Type)
                })
            })
            .collect();
        if constants.is_empty() && self.constants.is_empty() {
            // Nothing changes: no encoding to hash again.
            return self;
        }
        constants.sort_by(|a, b| a.0.cmp(&b.0));
        constants.dedup_by(|later, earlier| later.0 == earlier.0);
        if self.constants.is_empty() && self.in_place.is_empty() {
            // The `const` lines end the encoding (no `inplace` line yet), and FNV-1a's state is its hash: the hash goes
            // on over them alone (the rest of the summary is not encoded again).
            self.constants = constants;
            let mut lines = String::new();
            self.encode_constants(&mut lines);
            self.hash = fnv1a64_from(self.hash, lines.as_bytes());
        } else {
            self.constants = constants;
            self.hash = fnv1a64(self.encode().as_bytes());
        }
        debug_assert_eq!(self.hash, fnv1a64(self.encode().as_bytes()));
        self
    }

    /// What every importer of the declared export `name` reads, whenever its read produces a
    /// value ([`constants`]: a top-level `const` the module never writes, folded to a bounded
    /// primitive, or a read of the build's environment); `None`: not proven.
    pub fn constant(&self, name: &str) -> Option<&Constant> {
        self.constants
            .binary_search_by(|(constant, _)| constant.as_str().cmp(name))
            .ok()
            .map(|index| &self.constants[index].1)
    }

    /// The exported constants ([`Summary::constant`]), sorted by name.
    pub fn constants(&self) -> &[(String, Constant)] {
        &self.constants
    }

    /// The summary with `in_place` ([`Summary::in_place`]); a name that is no declared value
    /// export is left out, and so is a repeated name or an empty list.
    pub fn with_in_place(
        mut self,
        in_place: impl IntoIterator<Item = (String, Vec<String>)>,
    ) -> Summary {
        let mut in_place: Vec<(String, Vec<String>)> = in_place
            .into_iter()
            .filter(|(name, keys)| {
                !keys.is_empty()
                    && self.export(name).is_some_and(|export| {
                        matches!(export.binding, Binding::Local(kind) if kind != ExportKind::Type)
                    })
            })
            .map(|(name, mut keys)| {
                keys.sort_unstable();
                keys.dedup();
                (name, keys)
            })
            .collect();
        if in_place.is_empty() && self.in_place.is_empty() {
            return self;
        }
        in_place.sort_by(|a, b| a.0.cmp(&b.0));
        in_place.dedup_by(|later, earlier| later.0 == earlier.0);
        self.in_place = in_place;
        self.hash = fnv1a64(self.encode().as_bytes());
        self
    }

    /// The summary with ruling UC's `hooks` and `providers` ([`solid_semantic::hooks`]): a hook
    /// whose name is no declared value export is left out. Their lines end the encoding.
    pub fn with_hooks(
        mut self,
        hooks: impl IntoIterator<Item = Hook>,
        providers: impl IntoIterator<Item = Provider>,
    ) -> Summary {
        let mut hooks: Vec<Hook> = hooks
            .into_iter()
            .filter(|hook| {
                self.export(&hook.name).is_some_and(|export| {
                    matches!(export.binding, Binding::Local(kind) if kind != ExportKind::Type)
                })
            })
            .collect();
        let mut providers: Vec<Provider> = providers.into_iter().collect();
        if hooks.is_empty()
            && providers.is_empty()
            && self.hooks.is_empty()
            && self.providers.is_empty()
        {
            return self;
        }
        hooks.sort_unstable();
        hooks.dedup();
        providers.sort_unstable();
        providers.dedup();
        self.hooks = hooks;
        self.providers = providers;
        self.hash = fnv1a64(self.encode().as_bytes());
        self
    }

    /// Ruling UC: the contexts the exported hook `name` reads, when it is a context hook
    /// ([`Hook`]); empty otherwise.
    pub fn hooks(&self, name: &str) -> &[Hook] {
        let start = self.hooks.partition_point(|hook| hook.name.as_str() < name);
        let end = start + self.hooks[start..].partition_point(|hook| hook.name == name);
        &self.hooks[start..end]
    }

    /// Ruling UC: the module's provider tags ([`Provider`]), sorted.
    pub fn providers(&self) -> &[Provider] {
        &self.providers
    }

    /// The props the declared export `name`, a component, is proven to insert in place
    /// ([`in_place`]: #118's rule, by the module's own functions), sorted; `None`: none proven.
    pub fn in_place(&self, name: &str) -> Option<&[String]> {
        self.in_place
            .binary_search_by(|(export, _)| export.as_str().cmp(name))
            .ok()
            .map(|index| self.in_place[index].1.as_slice())
    }

    /// Every export with props in place ([`Summary::in_place`]), sorted by name.
    pub fn in_place_exports(&self) -> &[(String, Vec<String>)] {
        &self.in_place
    }

    /// What the summary proves of the declared export `name` ([`Fact`]): its constant, or the
    /// props it inserts in place.
    pub fn fact(&self, name: &str) -> Option<Fact> {
        if let Some(constant) = self.constant(name) {
            return Some(Fact::Constant(constant.clone()));
        }
        self.in_place(name).map(|keys| Fact::InPlace(keys.to_vec()))
    }

    /// Whether the declared export `name`'s value has its declaration's own type, never an
    /// alias of one: a function or class declaration, an enum, or a `const` with no type
    /// annotation initialized by a function, arrow or class expression or a literal, an
    /// object, an array, a template, JSX or an operator's result (no type assertion). Such a
    /// value is never Solid's `Accessor<T>`: a host decides "is this import an accessor" from
    /// it without the type layer (ARCHITECTURE.md D12).
    pub fn plain(&self, name: &str) -> bool {
        self.plain
            .binary_search_by(|plain| plain.as_str().cmp(name))
            .is_ok()
    }

    /// The plain exports ([`Summary::plain`]), sorted.
    pub fn plain_exports(&self) -> &[String] {
        &self.plain
    }

    /// Whether the module starts with `"use server"`: every value it exports is a server
    /// function, and its client build holds nothing but references.
    pub fn server(&self) -> bool {
        self.server
    }

    /// Every export, sorted by name.
    pub fn exports(&self) -> &[Export] {
        &self.exports
    }

    /// The export named `name`, declared or re-exported by name here (not through a star).
    pub fn export(&self, name: &str) -> Option<&Export> {
        self.exports
            .binary_search_by(|export| export.name.as_str().cmp(name))
            .ok()
            .map(|index| &self.exports[index])
    }

    /// The specifiers of `export * from "…"`, sorted.
    pub fn stars(&self) -> &[String] {
        &self.stars
    }

    /// The specifiers this summary forwards exports from (re-exports and stars), sorted,
    /// without repeats: the imports whose resolution an importer's view of this module depends
    /// on.
    pub fn forwarded_specifiers(&self) -> Vec<&str> {
        let mut specifiers: Vec<&str> = self
            .exports
            .iter()
            .filter_map(|export| match &export.binding {
                Binding::ReExport { specifier, .. } => Some(specifier.as_str()),
                Binding::Local(_) => None,
            })
            .chain(self.stars.iter().map(String::as_str))
            .collect();
        specifiers.sort_unstable();
        specifiers.dedup();
        specifiers
    }

    /// The 64-bit FNV-1a hash of [`Summary::encode`]: stable across processes, platforms and
    /// compiler builds of the same [`FORMAT_VERSION`].
    pub fn hash(&self) -> u64 {
        self.hash
    }
}

/// FNV-1a, 64 bits: small, stable, and enough for change detection of a few hundred bytes (no
/// adversary picks the summaries).
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    fnv1a64_from(0xcbf2_9ce4_8422_2325, bytes)
}

/// [`fnv1a64`] of a text that starts with one whose hash is `hash` and goes on with `bytes`.
fn fnv1a64_from(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}
