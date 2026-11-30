//! The messages, as tsrs v0.19.0 marshals and unmarshals them (`tsrs_contentmapper/src/hostimpl.rs`).
//!
//! Decoding is tolerant the way Go's `encoding/json` is: unknown members are ignored and `null`
//! leaves the zero value, so additive protocol changes do not break us. Encoding leaves out empty
//! optional members, as the host's `omitempty` tags do.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::segments::Segment;

/// `positionEncoding`: the coordinate space of every offset a mapper returns.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum PositionEncoding {
    /// UTF-8 bytes. What Rust strings and tsrs use natively.
    #[serde(rename = "utf-8")]
    Utf8,
    /// UTF-16 code units, as JavaScript strings index.
    #[serde(rename = "utf-16")]
    Utf16,
}

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// `initialize` params.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeParams {
    /// BCP 47 locale for mapper-authored messages, when configured.
    #[serde(default, deserialize_with = "null_as_default")]
    pub locale: String,
    /// The encodings the host accepts (`["utf-8", "utf-16"]` from tsrs).
    #[serde(default, deserialize_with = "null_as_default")]
    pub position_encodings: Vec<String>,
}

/// `initialize` result.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeResult {
    pub position_encoding: PositionEncoding,
    /// Prefix of every mapper-authored diagnostic code (`error <source><code>`). Non-empty, and
    /// not `typescript`, `tsc` or a TypeScript extension (tsrs rejects those).
    pub diagnostic_source: String,
}

/// `openProject` params.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenProjectParams {
    /// Absolute tsconfig path, or empty.
    #[serde(default, deserialize_with = "null_as_default")]
    pub config_file_name: String,
    /// Opaque, process-local handle the host assigns.
    #[serde(default, deserialize_with = "null_as_default")]
    pub project_handle: String,
    /// The `contentMappers[].options` object, raw.
    #[serde(default)]
    pub options: Option<Value>,
    /// The compiler options the manifest's `compilerOptions` names.
    #[serde(default)]
    pub compiler_options: Option<Value>,
}

/// `openProject` result. `configIdentity` and `watchedFiles` are only for mappers that declare
/// `dynamicConfig`; a static mapper answers `{}`.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenProjectResult {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub config_identity: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub watched_files: Vec<String>,
}

/// `closeProject` params.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseProjectParams {
    #[serde(default, deserialize_with = "null_as_default")]
    pub project_handle: String,
}

/// `transform` params.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransformParams {
    /// Absolute name of the mapped file.
    #[serde(default, deserialize_with = "null_as_default")]
    pub file_name: String,
    /// Its text.
    #[serde(default, deserialize_with = "null_as_default")]
    pub content: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub project_handle: String,
}

/// A mapper-authored error, in **original** coordinates of the chosen encoding. tsrs reports it
/// as `error <diagnosticSource><code>: <messageText>`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapperDiagnostic {
    pub message_text: String,
    pub start: u32,
    pub length: u32,
    pub code: i32,
}

/// `transform` result: the virtual file and its span map.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransformResult {
    /// The virtual text tsrs parses, named `<fileName><extension>`.
    pub text: String,
    /// One of `.js .jsx .mjs .cjs .ts .tsx .mts .cts .json`.
    pub extension: String,
    /// Ordered, disjoint (in virtual space) segments. Empty means fully synthesized.
    pub mappings: Vec<Segment>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<MapperDiagnostic>,
}

/// Extensions tsrs accepts for a virtual file (`tsrs_tsoptions/src/contentmappers.rs`).
pub const VIRTUAL_EXTENSIONS: [&str; 9] = [
    ".js", ".jsx", ".mjs", ".cjs", ".ts", ".tsx", ".mts", ".cts", ".json",
];

/// A JSON-RPC error a handler returns. Never use it for user input: every RPC error counts
/// toward tsrs's budget of 5 failed transforms per run, after which the mapper is disabled.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

impl RpcError {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL_ERROR: i64 = -32603;

    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(Self::INTERNAL_ERROR, message)
    }
}
