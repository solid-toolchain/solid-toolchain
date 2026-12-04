<!-- solid/imports: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/imports` | `import { X }` from `solid-js`/`@solidjs/web` that provably does not link when the file runs (`Ask::MissingExport`, a gate the project host answers from its resolver's runtime link fact: no file the module can load, from any installed copy and under any `exports` condition set, exports the name), where eslint-plugin-solid's `v2` table (`preferred_source`) places `X` in the other module; only where the file is known unchecked (`TypeScope::Unchecked`); not a name the module re-exports (the same binding), not with a forwarded alias that may redirect a Solid specifier (`CheckCx::solid_host`); gates, so nothing without a project host; not type-only specifiers, default or namespace imports | the specifier moved as written, when the file has a value import of the preferred module and the import links there (`Ask::ExportedBy`): the declaration's module rewritten when it is alone, else `fix::remove_specifier` and the preferred module's first named import, or a new declaration before this one; never when a comment stands inside either declaration or before a new one |

## compiler-readme

| `solid/imports` | a name imported from `solid-js` or `@solidjs/web` that the module does not export (eslint-plugin-solid's `v2` table places it in the other), only in JavaScript that TypeScript neither checks (TS2305 there) nor can emit; a name the module re-exports is not reported; decided from the installed packages (every copy, every `exports` condition), so only with a project host (`solid-check`, the language server), never in `check()` or the Vite plugin's `checks`; fix: the specifier moved into the file's import of the other module, never around a comment |

## architecture

- `solid/imports`: `import { X }` from `solid-js` or `@solidjs/web` that does not link (no file
  the module can load exports the name: `Ask::MissingExport`, from the resolver's runtime link
  fact), where eslint-plugin-solid's `v2` table places `X` in the other module, only in
  JavaScript that TypeScript does not check and no TypeScript program can emit (TS2305
  otherwise). A name the module re-exports is the same binding: not reported. Fixed by moving
  the specifier into the file's import of the other module when that import links
  (`Ask::ExportedBy`) and no comment stands in either declaration; nothing without a project
  host.

## lint-design-status

✅ shipped, narrowed (an import proven not to link under every installed copy and `exports` condition set, only in JavaScript that TypeScript neither checks nor can emit: TS2305 otherwise; a name the module re-exports is the same binding, not reported) ([`docs/rules/imports.md`](rules/imports.md))

## lint-design-plan

—

## lint-comparison

- [`imports`](../rules/imports.md): broken imports TypeScript does not check, from the packages' summaries
