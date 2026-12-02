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
- **Used by:** `solid_tsrx_typecheck` (`rename`), the project store (`solid_project`: every file it holds is loaded through
  `load`, and what it keeps is filtered by `admit`), the language server (`solid_lsp`: the
  syntax a hover or a related location reads). Workspace dependency without default features:
  a host turns TSRX on with its own `tsrx` feature.

## Key types and entry points

- `load(allocator, path, text, &LoadOptions) -> Result<FrontEnd, Diagnostic>`, `LoadOptions`
  (`tsrx`: read the file as TSRX whatever its extension), `Language::{Script, Tsrx}`,
  `Language::of(path)`.
- `FrontEnd { language, module, origin, css }`: `tokens()`, `source()`, `admits(&Diagnostic)`,
  `admits_span(Span)` (for what is not a diagnostic yet: a cross-module rule's use, a hover),
  `admits_suggestion(&Suggestion)`, `admit(Vec<Diagnostic>)`; without the reload (the one
  costly check, a load per group of fixes): `admits_suggestion_edits(&Suggestion)`,
  `admit_unverified(Vec<Diagnostic>)`.
- `suggestion_loads(Language, &str, &Suggestion)`: the reload alone, from the text (no tree), so
  a host that shows fixes only on request (`solid_project`'s `set_fix_checks_on_request`, for
  the language server and `solid-check`'s human output) checks a fix when it shows it.
  `suggestions_load(Language, &str, &[&Suggestion])`: the same verdicts for several fixes of one
  text, with a load per group of fixes whose edits keep clear of one another instead of a load
  per fix (a group that does not load is halved until each fix that fails is found alone; a fix
  that loads with the others is taken to load alone). `admit` and `solid_project`'s `fixes_of`
  use it: 1,024 fixes of a 12 KB `.tsrx` file took 4.5 s through a load each, 40 ms now.
- `identity()`: the front ends this build loads with (`script`, plus `tsrx <engine revision>`
  with the feature), part of the store's persistent cache key.
- `on_entry_boundaries(&Tokens, Span)`.
- `rename::renamable(&FrontEnd) -> Vec<Renamable>` (feature `rename`, implied by `tsrx`): the
  `.tsrx` bindings whose renames TypeScript cannot spell, a binding a shorthand attribute reads
  (TypeScript would write `<input {label} />`), declared in the file (an import included), not
  exported by name, with one declaration and every occurrence authored; `Renamable::{name,
  occurrences, at, edits}`, the edits in TSRX's spelling (`title={label}`, `{ title: label }`,
  `title as label`, a dynamic tag's closing expression too). From the lowered tree's scoping
  (`oxc_semantic`), the origin table and `solid_tsrx::spelling`. One decision for two readers:
  the content mapper (through `solid_tsrx_typecheck`, which declines the rename to TypeScript
  there) and `solid-lsp` (which answers it).

## Invariants

- A script is authored throughout: its origin table is empty and the filters pass everything.
- A TSRX module is the tree the compile lowers (`solid_tsrx::lower_module`), with the origin
  recorded and the TSRX lexer set; recording changes nothing in the tree.
- A diagnostic on generated code only (empty span, or a span only generated nodes carry) is not
  admitted, except a compile error; a suggestion is admitted only when its edits are disjoint,
  each covers authored text on token boundaries, and the edited file loads again.
- Before that check, `admit` writes a TSRX fix in TSRX's spelling where the rules' TSX spelling
  has an exact one (`solid_tsrx::spelling`: a shorthand attribute `{value}` whose value a fix
  replaces becomes `value={...}`, an edit of a dynamic tag's `<{...}>` is made in its `</{...}>`
  too). The file's constructs are found once, and only when a diagnostic offers a fix; a fix
  still not TSRX is dropped. `admits_suggestion` itself checks a suggestion as given.
- `admit` = `admit_unverified`, then `suggestion_loads` on each fix kept; a caller of
  `admit_unverified` must ask `suggestion_loads` before it offers a fix.
- `admit` keeps a diagnostic the front end's copies repeat (same rule, span and message: a
  `@switch` discriminant read once per case) once, and an edit a suggestion repeats once.
  A script's diagnostics pass through unchanged.

## Tests

`cargo test -p solid_frontend` (`tests/load.rs`; `tests/rename.rs`: locals, imports,
destructuring, `@for`/`@switch` copies, a dynamic tag's closing expression, a component's
closing tag, and what stays TypeScript's, each renamed file loading again), and without TSRX:
`cargo test -p solid_frontend --no-default-features`.
