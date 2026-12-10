//! The facts a check reads through [`CheckCx`](crate::CheckCx), one file per fact package: each
//! file holds its accessors (an `impl CheckCx` block) and its cells (`Cells`, computed once per
//! run on first use), and [`Shared`] holds one field per file. A new fact adds one file here and
//! one line in [`Shared`] (README, "Adding a fact").

mod calls;
mod caught;
mod changes;
mod comments;
mod component_props;
mod components;
mod dead;
mod delivery;
mod depth;
mod effects;
mod escapes;
mod evaluation;
mod forwarded;
mod grants;
mod guards;
mod host;
mod hydration;
mod imports;
mod intrinsics;
mod listeners;
mod literal_consts;
mod modes;
mod mounts;
mod once_reads;
mod origins;
mod program;
mod props;
mod raw_text;
mod render;
mod retained;
mod returned;
mod rows;
mod server;
mod server_dom;
mod show;
mod snapshots;
mod spread_keys;
mod starvation;
mod styles;
mod templates;
mod types;
mod unread;
mod update_reach;
mod values;
mod writers_outside;
mod written;

pub use depth::TooDeep;
pub use effects::Effects;
pub use forwarded::Forward;
pub use grants::Grant;
pub use guards::{Guards, Place, Stabbed, at_or_before};
pub use host::Loads;
pub(crate) use hydration::handler_name;
pub(crate) use literal_consts::{Leaf, Literal, literal_leaves};
pub use render::{Render, Unbuilt, Unrendered};
pub use retained::Unused;
pub use show::Unlowered;
pub use styles::{StyleEntry, StyleObject, StyleValue, Unvalued};
pub use templates::{InvalidTemplate, Layout, LayoutRefused, Unlaid};
pub use writers_outside::Outside;

/// What several rules derive from the tree, computed once on first use: one field per file of
/// this module. One per module and generation: a host keeps it beside the tree, the facts and
/// the options it is filled from, and drops it with them (`solid_compile::Session` does, so its
/// check runs and the project's cross-module rule read the same slots). A slot answers for the
/// module it was first asked about.
#[derive(Default)]
pub struct Shared {
    /// The rules that read a fact resting on Solid's identity ([`CheckCx::reads_identity`]).
    identity_rules: std::cell::RefCell<Vec<&'static str>>,
    /// Whether another JSX runtime compiles the module ([`host::jsx_elsewhere`]).
    jsx_elsewhere: std::cell::OnceCell<bool>,
    /// The module's `const` objects a spread may read keys from ([`crate::writers`]).
    const_objects: std::cell::OnceCell<crate::writers::ConstObjects>,
    /// The module's native elements' proven namespaces ([`crate::writers::Namespaces`]).
    namespaces: std::cell::OnceCell<crate::writers::Namespaces>,
    render: render::Cells,
    retained: retained::Cells,
    rows: rows::Cells,
    imports: imports::Cells,
    /// [`CheckCx::outside_writers`]'s answer for the module.
    outside: std::cell::OnceCell<writers_outside::Outside>,
    /// The JSX elements with a spread [`CheckCx::spreads_closed`] does not close
    /// ([`CheckCx::spreads_around_closed`]), in source order.
    open_spreads: std::cell::OnceCell<Vec<oxc_span::Span>>,
    program: program::Cells,
    mounts: mounts::Cells,
    /// The JSX elements [`CheckCx::placed`] proves placed, by span start, primed for a host's
    /// rule that has no facts of the module (`crate::prime_writers_outside`).
    placed: std::cell::OnceCell<rustc_hash::FxHashSet<u32>>,
    literal_consts: literal_consts::Cells,
    modes: modes::Cells,
    listeners: listeners::Cells,
    dead: dead::Cells,
    changes: changes::Cells,
    unread: unread::Cells,
    origins: origins::Cells,
    server: server::Cells,
    styles: styles::Cells,
    rerendered: components::Cells,
    calls: calls::Cells,
    intrinsics: intrinsics::Cells,
    starvation: starvation::Cells,
    types: types::Cells,
    values: values::Cells,
    depth: depth::Cells,
    effects: effects::Cells,
    escapes: escapes::Cells,
    evaluation: evaluation::Cells,
    forwarded: forwarded::Cells,
    grants: grants::Cells,
    guards: guards::Cells,
    show: show::Cells,
    host: host::Cells,
    props: props::Cells,
    written: written::Cells,
    snapshots: snapshots::Cells,
    templates: templates::Cells,
    component_props: component_props::Cells,
    update_reach: update_reach::Cells,
    caught: caught::Cells,
    server_dom: server_dom::Cells,
    delivery: delivery::Cells,
    raw_text: raw_text::Cells,
    once_reads: once_reads::Cells,
    returned: returned::Cells,
    hydration: hydration::Cells,
}

impl Shared {
    /// The slots, with the host's emitter layout for the template verdicts
    /// ([`CheckCx::invalid_templates`](crate::CheckCx::invalid_templates)).
    pub fn with_layout(layout: Layout) -> Self {
        Self {
            templates: templates::Cells::with_layout(layout),
            ..Self::default()
        }
    }
}
