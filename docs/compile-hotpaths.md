# Compile hot paths

Where a release `transform` spends its time, and what was made faster without changing a byte of
output (2026-12-01, Apple Silicon, 14 cores, shared with other build jobs).

## Method

A scratch driver (not committed) called `solidjs_compiler::transform` in a loop on one thread,
with the options the Vite plugin passes (`filename` and `root` absolute, `sourceMap: true`):

| Mode | Options |
| --- | --- |
| `dom` | `generate: "dom"` |
| `ssr` | `generate: "ssr"`, `hydratable` |
| `dev` | client dev: `dom`, `hydratable`, `dev`, `passes: { sourceNames: { locations }, lazy, refresh }` |
| `ssrdev` | server dev: `ssr`, `hydratable`, `passes: { sourceNames: { locations }, lazy }` |
| `build`, `buildssr` | app build: `dom` / `ssr`, `hydratable`, `passes: { lazy }` |

Inputs: every `.tsx`/`.jsx` of the fetched corpus (`packages/compiler/corpus/.cache`, 9 projects)
and the Babel-plugin DOM and SSR fixtures, 3,576 files, 7.9 MB; and the 296 `.tsx` files of
codeimage at `bba0b86` (`docs/real-apps/codeimage.md`).

Profiles: `samply record --unstable-presymbolicate` on a release build with
`CARGO_PROFILE_RELEASE_DEBUG=line-tables-only`, aggregated by function (self and inclusive).

Timing: the machine was shared (load average 3 to 30), so wall time and `rusage` instruction
counts were too noisy (an unchanged path moved up to 6%). Each number below is the best
per-iteration **thread CPU time** over 3 to 6 rounds of 8 iterations, the binaries alternating
within each round; an untouched mode stays within ±1% between binaries. Changes under 1% were
also checked by their share of profile samples.

## Hot spots

Share of samples in the baseline (main at `01de7d9`), corpus inputs:

| Where | Crate | dom | ssr | dev |
| --- | --- | ---: | ---: | ---: |
| Printing: codegen, source map building and JSON | `solid_kernel::print` (oxc_codegen, oxc_sourcemap) | 22.7% | 21.1% | 14.3% |
| JSX splice: plans laid out and emitted | `solid_passes::jsx`, `solid_emit_dom`/`_ssr`, `solid_plan` | 23.4% | 26.6% | 15.5% |
| Facts on the untouched tree | `solid_semantic` (oxc_semantic `SemanticBuilder` 6%) | 11.3% | 10.9% | 11.2% |
| Parsing | `solid_syntax` (oxc_parser) | 10.3% | 10.1% | 5.8% |
| `malloc`/`free`, spread over every crate | — | 13.2% | 12.9% | 11.8% |
| `getcwd` for relative paths (3 per module, 2 needless) | `solid_kernel::location::relative_path` | — | — | ~19% |
| Template markup validation (html5ever parse per template) | `solid_html::validate` | 5.1% | 5.5% | 3.2% |
| SSR props hoisting walk | `solid_emit_ssr::hoist` | — | 7.0% | — |
| JSX classification, per AST node | `solid_semantic::jsx::Collector::leave_node` | 3.6% | 3.3% | 1.9% |
| Helper imports: `format!` of the local name at every request | `solid_emit_dom`/`_ssr` → `solid_kernel::names` | 1.9% | 0.7% | 1.3% |
| `a=<b />` pre-scan, byte by byte | `solid_syntax::normalize_jsx_attribute_values` | 1.6% | 1.3% | 0.7% |
| JSX text trimming: three copies per text | `solid_plan::text::trim_jsx_text` | 1.5% | 1.5% | 0.9% |
| Line table, char by char | `solid_kernel::location::Lines::new` | — | — | 1.3% |

(`dev` here passes no `root`; with the plugin's `root`, `getcwd` is 3 calls per module.)

## Changes

In this order on `main`; each keeps `solid-diff` at 0 moved (snapshot and corpus, with the
analysis cache on and off), `--repeat` at 0 differ, the `--passes` report identical, and the
short fuzz run green.

| Change | dom | ssr | dev | ssrdev | build | buildssr |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `relative_path` reads the working directory only for a relative path or a missing root | | | −5.8% | −4.4% | | |
| The refresh pass's analysis options do not resolve the location base | | | −7.2% | | | |
| Template validation settles plain nesting without html5ever | −3.7% | −4.7% | −2.7% | −4.4% | −4.5% | −3.6% |
| The `a=<b />` pre-scan finds `=` with `memchr` | −0.9% | −0.7% | −0.6% | −1.0% | −0.7% | −1.8% |
| Helper imports build the local name only when new | −1.1% of samples | | | | | |
| `trim_jsx_text` collapses the kept lines as it joins them | −0.6% of samples | | | | | |
| `Lines::new` finds terminators with `memchr3` | | | −0.7% of samples | | | |
| **All, corpus** | **−6.0%** | **−6.3%** | **−17.8%** | **−10.2%** | **−6.9%** | **−5.3%** |
| **All, codeimage** | **−6.9%** | **−6.8%** | **−13.0%** | **−13.0%** | **−6.0%** | **−5.9%** |

The validation fast path answers "valid" only for markup the WHATWG tree builder provably
inserts token by token: elements it treats as "any other" tag or as formatting elements, the
`<p>`-closing block elements, headings, list items, `form`, `a` and `button` when nothing would
close or reopen them, void elements without end tags, SVG content without HTML breakout tags,
and every end tag closing the current node. Anything else goes to html5ever as before;
`validate::tests::fast_path_agrees_with_the_parser` checks the claim against html5ever on random
trees (3 million locally, 40,000 in the test).

## Not done

- **Printing and source maps (~22%)** are oxc's: `SourcemapBuilder::add_source_mapping`,
  `add_name`, the JSON escape of `sourcesContent`. Nothing on our side calls them more than once
  per compile.
- **The second scoping build on the passes path (4% of dev).** `Session::facts` builds scoping
  before the passes and again after they change the tree. Reusing the first would need the passes
  to keep scoping current, in `solid_compile`.
- **The refresh pass's one `getcwd` per module (6% of dev).** Making the location base lazy
  saved under 1%: most modules register a component and need it. `path.relative(process.cwd())`
  is solid-refresh's contract; the plugin could pass `root` if that contract changed. Caching the
  working directory would be wrong after a `chdir`.
- **`Parenthesize` (1 to 2%)**, a whole-tree walk before printing for rare operand shapes.
  Skipping TS types would be faster, but an import type's options object holds expressions, so
  it is not provably output-identical.
- **`Collector::leave_node` (3%)** is per-node work on the JSX classification walk, already
  allocation-free.
- **SSR `hoist_props` (7%)** already runs only when a component wrote a getter.
- **`malloc` (12%)** is spread over many small owners (none above 1% after the changes above):
  plan trees, layouts, strings of the emitted template. An arena for plans would be a larger
  redesign.
