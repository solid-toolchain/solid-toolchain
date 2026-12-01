# solid_check_cli

`solid-check`: checks a whole project with the compiler's rules (D6) and the cross-module rules,
over the project host (`solid_project`, ARCHITECTURE.md D10). The first consumer of the host:
it loads the project once, prints every file's diagnostics, and with `--watch` keeps the same
store fed by file-system events.

**Layer.** A binary above the project layer: it depends on `solid_project` (the store, the
graph, the cross-module rules), `solid_compile` (the rule list) and `solid_kernel` (diagnostics,
line/column rendering), plus `ignore` (the walk), `notify` (watch) and `serde_json`. Nothing
depends on it.

## Usage

```sh
cargo run --release -p solid_check_cli -- [<dir>] [options]
# or: target/release/solid-check [<dir>] [options]
```

- Walks `<dir>` (default `.`) for `.jsx`, `.tsx`, `.js`, `.ts` files (not `.d.ts`), respecting
  `.gitignore`, `.ignore` and hidden files (`ignore`'s rules, also outside a git repository);
  `node_modules` is always skipped. Files are read on up to 4 threads: more contend in the
  kernel and only add system time.
- Loads every file into a `Project` with checks, in parallel (`SOLID_PROJECT_THREADS` sets the
  thread count), and prints each file's diagnostics, sorted by path:
  `path:line:column  severity  message  rule` (1-based line, 1-based UTF-16 column), then
  `N errors, M warnings in F of T files`.
- `--format json`: one JSON object, `{ files: [{ path, diagnostics: [{ rule, severity,
  message, line, column, endLine, endColumn, start, end, suggestions: [{ message, edits:
  [{ start, end, replacement }] }] }] }], errors, warnings, checked }` (`start`/`end`: byte
  offsets).
- Rules: every rule is on as a warning. `solid-check.json` at the root (or `--config <file>`):
  `{ "rules": { "<id>": "off" | "warn" | "error" }, "builtIns": [...], "staticMarker": "..." }`;
  `--rule <id>=<level>` (repeatable) wins over the file. `--list-rules` lists them. A compile
  error (a module that does not parse, or that the compiler refuses) is always an error.
- Exit code: 0 with no error (and, with `--deny-warnings`, no warning), 1 otherwise, 2 on a
  usage, configuration or I/O error.
- `--watch`: after the first report, waits for file-system events (batched within 30 ms),
  applies them with `Project::update`/`remove`, and prints only the files whose results
  changed among the edit's dirty set (`path: no problems` when a file's last diagnostic went
  away; one JSON object per batch with `--format json`). New files are filtered by the root
  `.gitignore` only.
- `--timings` (stderr): the walk, read and load times; in watch mode, per batch, the time in
  the store (`update`: parse, analysis, rules, summary, cutoff, cross-module recheck), the
  dirty set's size and the total including printing.

## Tests

`tests/cli.rs`: the walk (`.gitignore`, `node_modules`, `.d.ts`, other extensions), human and
JSON output, positions, the config file and flags, unknown rules and options, exit codes.
