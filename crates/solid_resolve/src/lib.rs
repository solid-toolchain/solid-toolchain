//! Module resolution for the project host (ARCHITECTURE.md D10): a [`NodeResolver`] behind
//! `solid_project`'s [`Resolver`](solid_project::Resolver) trait, and [`Packages`], which
//! loads the files it names into a [`Project`](solid_project::Project) lazily.
//!
//! - Relative and absolute specifiers written in project files go through
//!   [`RelativeResolver`](solid_project::RelativeResolver), against the project's files (an
//!   editor's unsaved files included), exactly as before.
//! - Everything else goes through [`oxc_resolver`] (the oxc project's port of webpack's
//!   `enhanced-resolve`): `tsconfig.json`/`jsconfig.json` `paths` and `baseUrl` (the nearest
//!   config that includes the importer, `extends` and `references` followed), `package.json`
//!   `exports` and `imports` under a configurable condition set ([`ResolveOptions`]), `module`
//!   and `main`, `.js` → `.ts` extension mapping, and symlinks followed to their real paths, so
//!   a workspace package linked into `node_modules` resolves to its files in the repository.
//! - A workspace package's `package.json` (one whose real path is outside `node_modules`)
//!   is read with its build outputs mapped back to its sources ([`manifest`]): `exports`,
//!   `imports`, `module` and `main` targets under `dist/` (or the package's `outDir`) point at
//!   the source file that exists under `src/` (or its `rootDir`), and the `source` field wins
//!   for the main entry. A workspace import then lands on a project file even when nothing was
//!   built.
//! - A file of a package outside the workspace (under `node_modules`) is answered as a path the
//!   project does not hold; [`Packages::load`] reads it, summarizes it (D8; no checks) and adds
//!   it, following its re-exports, so cross-module queries see through packages.
//!
//! Invalidation: see [`NodeResolver`].

mod js_config;
mod manifest;
mod packages;
mod programs;
mod resolver;
mod runtime;
mod scripts;

pub use manifest::rewrite_manifest;
pub(crate) use packages::parallel_map;
pub use packages::{MAX_LIBRARY_BYTES, Packages, Source};
pub use programs::{
    Unbounded, WalkedJson, extended_configs, is_cache_directory, is_config_name, is_json_name,
    is_program_input,
};
pub use resolver::{NodeResolver, Platform, REFRESH_WINDOW, ResolveOptions, in_node_modules};
