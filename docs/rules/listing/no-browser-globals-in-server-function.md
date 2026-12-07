<!-- solid/no-browser-globals-in-server-function: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-browser-globals-in-server-function` | an unbound `document` read in the body of a function the server-function pass extracts under the host's directive (`CheckCx::server_functions`, `server::extracted`; not a generator), where it is the body's first evaluation not proven to complete normally (`solid_semantic::effects`: everything before it, from the body's start, provably completes; a call, a member read, an `await` of anything but a primitive literal, a loop, `try`, an undecided branch or an earlier read stops it) and the mode facts prove it `Runs` in the server build (`CheckCx::reach`); only where the host attests the pass (`RenderConfig::server_directive` set: unknown without `serverDirective`) and no DOM shim (`RenderConfig::server_installs_dom` known `false`: the project's own attestation, `render.serverInstallsDom: false`, #291, unless its manifests name a known DOM installer or preload); not in a module that names `global`/`globalThis`/`require`, imports for side effects or a DOM installer, or calls `import()`, nor in one naming `@solidjs/web` where a redirect of Solid may apply (`CheckCx::solid_host`); in server-only code too, through the gate on TS2304/TS2349/TS2351/TS2552/TS2584 at the token (`report_where_accepted_anywhere`) ([`docs/rules/no-browser-globals-in-server-function.md`](../../docs/rules/no-browser-globals-in-server-function.md)) | none |

## check-readme-facts

- `no-browser-globals-in-server-function`: the pass's sites (`server_functions`), the host's attestations (`render_config`: `server_directive`, `server_installs_dom`), scoping, the effects oracle from the body's start (`effects`, `solid_semantic::effects`: one walk per site, kept, that stops at the first evaluation not proven pure), the mode facts (`reach`, for a branch and a candidate only), the coverage fact and types (`Ask::Rejected`, the gate form, in server code).

## compiler-readme

| `solid/no-browser-globals-in-server-function` | `document` read in a `"use server"` function the server-function pass extracts, where nothing before it can stop the body (no call, member read, `await` of a promise, guard on runtime data, `try`, callback or earlier read before it): no server runtime defines it, so it throws `ReferenceError`; only where the host says the pass runs (`serverDirective`) and its manifests rule out a DOM shim; not `window`, `localStorage` or another global some runtime defines; nothing TypeScript rejects (TS2584 without the DOM library); no fix (see `docs/rules/no-browser-globals-in-server-function.md`) |

## architecture

- `solid/no-browser-globals-in-server-function`: an unbound `document` read in a server function
  the pass extracts (`server::extracted`, the slot `CheckCx::server_functions`) that is the
  body's first evaluation not proven to complete normally (`solid_semantic::effects`), where
  M proves it runs in the server build; only `document` (no server runtime defines it); only
  where the host attests the pass (`serverDirective`) and no DOM shim (`server_installs_dom`),
  and TypeScript accepts the token (the `Ask::Rejected` gate, in server code).

## lint-design-status

✅ shipped, narrowed to what provably throws: `document` (no server runtime defines it) read in an extracted server function's body where everything before it provably completes and the mode facts prove it runs on the server; only where the host attests the pass and no DOM shim; nothing TypeScript rejects ([`docs/rules/no-browser-globals-in-server-function.md`](rules/no-browser-globals-in-server-function.md))

## lint-design-plan

`window`, `localStorage` and the other globals some runtime defines (no host attests the deployment's runtime); reads after a call or under runtime data, in callbacks or helpers, module-level `"use server"`; the Vite plugin's shim attestation (follow-up, #88)

## lint-comparison

- [`no-browser-globals-in-server-function`](../rules/no-browser-globals-in-server-function.md): only `document`, only where nothing before it can stop the server function's body, and only where the host attests the pass and no DOM shim; held to Solid 2.0.4's server-function runtime
