# solid_frontend

## Purpose

The tools' front ends (ARCHITECTURE.md D11): one entry, `load(allocator, path, text, options)`,
from a file to the `solid_syntax::Module` every layer above reads (spans in the original file),
its lossless token table (built on the first `tokens()` call) and its origin table (which nodes
the front end generated), whatever the language. The language is decided once per file; the
two tool-side filters (`admits`, `admits_suggestion`, `admit`) apply without the caller asking
which language it is.

## Layer

Above `solid_syntax` and the front ends (`solid_tsrx`), below the project layer
(`solid_project`); no analysis or pipeline crate. Nothing in the compiler depends on it.

## Depends on / Used by

- **Depends on:** `solid_kernel`, `solid_syntax`, `solid_tsrx` (feature `tsrx`, on by default).
- **Used by:** nothing yet; the store (`solid_project`) in D11 part 2.

## Key types and entry points

- `load(allocator, path, text, &LoadOptions) -> Result<FrontEnd, Diagnostic>`, `LoadOptions`
  (`tsrx`: read the file as TSRX whatever its extension), `Language::{Script, Tsrx}`,
  `Language::of(path)`.
- `FrontEnd { language, module, origin, css }`: `tokens()`, `source()`, `admits(&Diagnostic)`,
  `admits_suggestion(&Suggestion)`, `admit(Vec<Diagnostic>)`.
- `on_entry_boundaries(&Tokens, Span)`.

## Invariants

- A script is authored throughout: its origin table is empty and the filters pass everything.
- A TSRX module is the tree the compile lowers (`solid_tsrx::lower_module`), with the origin
  recorded and the TSRX lexer set; recording changes nothing in the tree.
- A diagnostic on generated code only (empty span, or a span only generated nodes carry) is not
  admitted, except a compile error; a suggestion is admitted only when each edit covers authored
  text on token boundaries and the edited file loads again.

## Tests

`cargo test -p solid_frontend` (`tests/load.rs`), and without TSRX:
`cargo test -p solid_frontend --no-default-features`.
