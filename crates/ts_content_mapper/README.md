# ts_content_mapper

## Purpose

The TypeScript 7.1 content-mapper protocol, as tsrs v0.19.0 runs it, for mappers written in
Rust: Content-Length JSON-RPC framing over stdio, the `initialize` / `openProject` /
`transform` / `closeProject` messages, a server that answers `transform` concurrently and out
of order, and span maps (`[virtualStart, virtualLength, originalStart, originalLength, kind,
features?]`) with a checker that enforces tsrs's rules. Design: `docs/typecheck-design.md`.

## Layer

Leaf (tooling). Depends on no other crate of this repository, no oxc and no tsrs, so mappers
pinning different oxc versions (Solid's `.tsrx`, ReactiveScript's `.rx`) can share it, and no
Apache-2.0 code is linked: it speaks the protocol only.

## Depends on / Used by

- **Depends on:** `serde`, `serde_json`.
- **Used by:** `solid_tsrx_mapper`.

## Key types and entry points

- `serve(&mapper, input, output, ServeOptions)` and the `Mapper` trait: `src/server.rs`.
  Lifecycle requests are answered on the reader thread in order; `transform` goes to a pool of
  `ServeOptions::threads` workers and is answered as it finishes. Panics become `-32603`
  errors; unknown methods `-32601`; bad JSON `-32700`; notifications are ignored; EOF returns.
- `framing::{read_frame, write_frame}`: `src/framing.rs`.
- Messages (`InitializeParams`, `TransformResult`, `MapperDiagnostic`, `RpcError`, …):
  `src/protocol.rs`. Decoding ignores unknown members and treats `null` as empty, like the
  host's Go-style decoder.
- `Segment`, `Kind`, `segments::feature`, `validate`, `validate_result`,
  `verbatim_segments` (equal-text runs to a valid verbatim map, counting what it drops):
  `src/segments.rs`.

## Invariants

- What `validate` accepts, tsrs accepts (`tsrs_spanmap::SpanMap::validate` and the host's
  code-point check): ordered and disjoint in virtual space, in bounds on both sides, verbatim
  segments byte-equal with equal lengths, known features, offsets on UTF-8 boundaries. Original
  ranges may overlap and run out of order; gaps are synthesized text.
- Offsets in the checker are UTF-8 bytes.
- Handlers must not return RPC errors for user input: each counts toward tsrs's budget of 5
  failed transforms per run, after which the mapper is disabled.

## Tests

`cargo test -p ts_content_mapper`: framing (frames split across reads, other headers, missing
or bad lengths, truncation), the checker (each rejection, gaps, out-of-order originals), and
`tests/serve.rs` (the lifecycle with tsrs's JSON, out-of-order answers, protocol errors,
panics, framing errors).
