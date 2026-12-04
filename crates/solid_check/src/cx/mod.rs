//! The facts a check reads through [`CheckCx`](crate::CheckCx), one file per fact package: each
//! file holds its accessors (an `impl CheckCx` block) and its cells (`Cells`, computed once per
//! run on first use), and [`Shared`] holds one field per file. A new fact adds one file here and
//! one line in [`Shared`] (README, "Adding a fact").

mod calls;
mod comments;
mod components;
mod depth;
mod evaluation;
mod host;
mod imports;
mod modes;
mod origins;
mod prototypes;
mod render;
mod retained;
mod server;
mod show;
mod snapshots;
mod styles;
mod types;
mod values;
mod written;

pub use depth::TooDeep;
pub use prototypes::Extended;
pub use render::{Render, Unbuilt, Unrendered};
pub use retained::Unused;
pub use show::Unlowered;
pub use styles::{StyleEntry, StyleObject, StyleValue, Unvalued};

/// What several rules derive from the tree, computed once on first use: one field per file of
/// this module. One per module and generation: a host keeps it beside the tree, the facts and
/// the options it is filled from, and drops it with them (`solid_compile::Session` does, so its
/// check runs and the project's cross-module rule read the same slots). A slot answers for the
/// module it was first asked about.
#[derive(Default)]
pub struct Shared {
    render: render::Cells,
    retained: retained::Cells,
    imports: imports::Cells,
    modes: modes::Cells,
    origins: origins::Cells,
    server: server::Cells,
    styles: styles::Cells,
    rerendered: components::Cells,
    calls: calls::Cells,
    types: types::Cells,
    values: values::Cells,
    depth: depth::Cells,
    evaluation: evaluation::Cells,
    show: show::Cells,
    host: host::Cells,
    prototypes: prototypes::Cells,
    written: written::Cells,
    snapshots: snapshots::Cells,
}
