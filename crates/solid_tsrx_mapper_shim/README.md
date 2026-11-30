# solid_tsrx_mapper_shim

## Purpose

`solid-tsrx-mapper-shim`, shipped as `bin/solid-tsrx-mapper.exe` in `packages/tsrx-mapper`: the
file tsrs and TypeScript 7.1 start on Windows for the package's `exec: ["./bin/solid-tsrx-mapper"]`
(both try `<path>.exe` first there). It runs `SOLID_TSRX_MAPPER_BINARY`, else the platform
package's `solid-tsrx-mapper`, else `node launcher.mjs`, with this process's arguments and stdio.
macOS and Linux use the `sh` script of the same name, which does the same. Design:
`docs/typecheck-design.md` §8.1.

## Layer

Tooling. No dependencies; nothing depends on it.

## Entry points

`src/main.rs`. Unix replaces the process (`exec`); Windows runs the binary as a child with
inherited stdio handles and exits with its code.

## Invariants

- The package directory comes from the canonical path of the executable (pnpm's symlinks and
  junctions resolved), and paths are built without `..` or `/`, which a verbatim Windows path
  (`\\?\`) does not interpret.
- Platform packages are tried for the build's own architecture first, then the other one of the
  same OS (an x64 shim emulated on Windows on Arm starts the arm64 binary the package manager
  installed).

## Tests

`packages/tsrx-mapper/test/e2e.mjs`: the `installed-shim` run puts it in place of the `sh` script
on macOS and Linux; on Windows (CI) every fixture runs through it.
