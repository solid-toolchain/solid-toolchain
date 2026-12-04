<!-- solid/no-browser-globals-in-server-function: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-browser-globals-in-server-function` | an unbound `document` read (not written, not under `typeof`/`delete`) directly in the body of a function the server-function pass extracts under the host's directive (`CheckCx::server_functions`, `server::extracted`; not a generator, not in a nested function, class, JSX, `try`, `with` or the parameters), where the mode facts prove it `Runs` in the server build (`CheckCx::reach`); not in a module whose text names `globalThis`/`global.`, nor in one naming `@solidjs/web` where a redirect of Solid may apply (`CheckCx::solid_host`: M folds `isServer` by specifier); in server-only code too, through the gate on TS2304/TS2349/TS2351/TS2552/TS2584 at the token (`report_where_accepted_anywhere`) ([`docs/rules/no-browser-globals-in-server-function.md`](../../docs/rules/no-browser-globals-in-server-function.md)) | none |

## check-readme-facts

- `no-browser-globals-in-server-function`: the pass's sites (`server_functions`), scoping, the mode facts (`reach`, for a candidate only), the coverage fact and types (`Ask::Rejected`, the gate form, in server code).

## compiler-readme

| `solid/no-browser-globals-in-server-function` | `document` read directly in a `"use server"` function the server-function pass extracts, where it runs whenever the function is called (not under a `typeof` guard, runtime data, `try`, a callback or a helper): no server runtime defines it, so it throws `ReferenceError`; not `window`, `localStorage` or another global some runtime defines; nothing TypeScript rejects (TS2584 without the DOM library); no fix (see `docs/rules/no-browser-globals-in-server-function.md`) |

## architecture

- `solid/no-browser-globals-in-server-function`: an unbound `document` read directly in a server
  function the pass extracts (`server::extracted`, the slot `CheckCx::server_functions`), where M
  proves it runs in the server build; only `document` (no server runtime defines it); only where
  TypeScript accepts the token (the `Ask::Rejected` gate, in server code).

## lint-design-status

✅ shipped, narrowed to what provably throws: `document` (no server runtime defines it) read directly in an extracted server function's body where the mode facts prove it runs on the server; nothing TypeScript rejects ([`docs/rules/no-browser-globals-in-server-function.md`](rules/no-browser-globals-in-server-function.md))

## lint-design-plan

`window`, `localStorage` and the other globals some runtime defines; reads under runtime data, in callbacks or helpers, module-level `"use server"` (follow-up)

## lint-comparison

- [`no-browser-globals-in-server-function`](../rules/no-browser-globals-in-server-function.md): only `document`, only where it runs whenever the server function is called; held to Solid 2.0.4's server-function runtime
