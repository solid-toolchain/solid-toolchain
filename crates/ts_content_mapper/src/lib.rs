//! The TypeScript 7.1 content-mapper protocol as tsrs v0.19.0 runs it, for mappers written in
//! Rust: Content-Length JSON-RPC framing over stdio ([`framing`]), the messages ([`protocol`]),
//! a server that answers `transform` concurrently and out of order ([`serve`]), and span maps
//! with a checker that enforces tsrs's rules ([`segments`]).
//!
//! No oxc and no tsrs dependency, so any mapper can share it whatever oxc it pins (Solid's
//! `.tsrx` mapper, ReactiveScript's `.rx` one), and nothing Apache-2.0 is linked: we speak the
//! protocol only (`docs/typecheck-design.md` §6.2).

pub mod framing;
pub mod protocol;
pub mod segments;
mod server;

pub use protocol::{
    CloseProjectParams, InitializeParams, InitializeResult, MapperDiagnostic, OpenProjectParams,
    OpenProjectResult, PositionEncoding, RpcError, TransformParams, TransformResult,
};
pub use segments::{Kind, Segment, SegmentError, validate, validate_result, verbatim_segments};
pub use server::{Mapper, ServeOptions, serve};
