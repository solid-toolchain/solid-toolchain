# Boolean enumerated attributes during hydration

[Issue #376](https://github.com/yumemi-thomas/solid-toolchain/issues/376) proposes extending
`no-boolean-enumerated-attribute` to positions where SSR can only emit the element described by the
client. [Issue #370, item 4](https://github.com/yumemi-thomas/solid-toolchain/issues/370) traces the
current gate to the #364 review and sol-pr22-r2 B1. The review files were absent from the fetched
repository. The existing tests and [rule documentation](../rules/no-boolean-enumerated-attribute.md)
preserve the branch-adoption counterexample.

## What must be proven

In Solid 2.0.4 a template root can claim a parsed server node by hydration key. Static descendants can
come from that claimed template by child traversal. Owner creation order, scoped hydration IDs,
branch and row execution, and HTML parsing all matter to the mapping. Multiple nodes of the same tag
can be claimed successfully in the wrong order. Ordinary attribute setters skip connected nodes
while they are hydrating. A reflected property setter, a ref callback, or a later reactive write can
still change the DOM.

Keep the existing constant, reach, layout, per-mode writer, attribute-state, and TypeScript checks.
Where hydration is possible, require a positive proof over **every admitted server/client pair**
that reaches the candidate. The proof needs these facts.

1. **Pair.** The client hydrates the server output for this root and this hydration scope, using
   the attested module resolutions, renderer and compiler options. Account for build-specific
   entry points, conditions, props, and transformations. Shared source text and matching tag
   names leave the pairing open.
2. **Position.** At the candidate's claim, every feasible execution that displays the position maps
   it to a parser-preserved HTML node in the matching root and namespace. Prove the key/owner
   schedule and template descendant traversal far enough back to exclude interference from
   branches, preceding siblings, row count/order, insertion or forwarding, and raw HTML that
   can alter the relevant tree or keys. If the site can miss its key or leave another node visible,
   prove the disposition and the attribute of the visible node before making a hydration claim.
3. **Writer and outcome.** Every feasible SSR emitter at that position must write the same tag,
   namespace, relevant attribute text or absence, and rule-relevant default state as the candidate.
   Prove it with the effective winner and print in hydratable SSR, and account for hydration-time
   writers to that sink through the first settled render. A proven single source site with the same
   winning attribute in both builds suffices. Equivalent alternatives can also suffice if every
   claimant gives the same result. A single source site can emit different values in the two builds.
   Later application updates, including event handlers, are outside the initial-render claim.

A first implementation could prove a closed, paired hydration root with a wholly static native
template and a literal boolean sink. A straight-line chain of static native children and siblings
qualifies when the parser preserves the layout and there are no unresolved key, content, or sink
writers. Treat an exported component with unknown callers as an unproven root. Facts that prove a
site is emitted or that its own fresh template contains the attribute do not establish who claims
its SSR position. A known `hydratable: true` does not attest a server/client pair by itself. Under
`NoHydration` a separate proof of server-only emission can establish the same attribute defect in
the visible markup.

## Runtime evidence

The names below are cases of `hydration_twins_attest_candidate_shapes` in
[the equivalence tests](../../crates/solid_equiv/tests/no_boolean_enumerated_attribute.rs). Each
runtime case uses this compiler, the pinned Solid 2.0.4 server's `renderToString`, parsed markup,
and the real client `hydrate`. Both compiler and runtime run in production and development. Fresh
rendering is a control. The observations include the target's parsed attribute, its `draggable`
IDL value, object identity and Solid's completed-claim set. For the standalone editable div,
autocorrection is inferred from the HTML used-state rule. jsdom does not run an autocorrection
engine or simulate dragging gestures.

“Safe” describes the stated, proven shape. “Unsafe” describes generalizing from the local JSX to
a hydration diagnostic. Unsafe cases assert that the rule stays silent under known or unknown
hydration. Here `"" / false` means an empty attribute and a false IDL state. `"true" / true` means
the keyword with a true IDL state.

| Shape | Safe / unsafe | Evidence and visible outcome |
| --- | --- | --- |
| Paired plain root; static native siblings | Safe with proven root and layout | `plain`, `static-siblings`. Both keep `"" / false`. The static descendant is retained through its claimed parent. |
| Paired literal `false` | Safe with proven root and layout | `img-false`, `autocorrect-false`. Attribute absent in both. Image IDL is true, standalone editable div's used autocorrection state is On. |
| Constant `<Show>`, ternary, and `&&` | Safe with invariant selection and position | `same-show`, `same-ternary`, `same-and`. Each keeps `"" / false`. |
| Different `isServer` branches or `<Show>` fallback | Unsafe | `swapped-sibling`, `and-siblings`, `show-fallback`. The client claims the server's `"true" / true` node. The ternary's client click handler sees the server's node. |
| `<Switch>` / `<Match>` | Unsafe without equivalent ordered match and fallback behavior | `switch-match`. The other match's `"true" / true` survives. |
| `<For>` / `<Index>` | Safe for the proven fixed rows. Unsafe with unknown row alignment, fallback or row template | `for-fixed` retains two empty/false rows. `for-keyed-reordered` and `for-index-reordered` pair the client boolean handler with the server keyword row. Solid 2 uses `<For keyed={false}>` for the index-based form. |
| `<Dynamic>` | Unsafe without resolving target, allocation and forwarded props | `dynamic-component`. The client claims the other component's keyword node. |
| `<Suspense>` / `<Loading>`, `<Errored>` | Safe for the synchronous ready case with a proven boundary path. Unsafe with possible pending or throwing paths | `loading-ready` claims an empty/false node. `loading-pending` and `errored-fallback` leave unclaimed keyword fallbacks visible with this runner's bootstrap. Solid 2 calls the loading boundary `Loading`. |
| `<NoHydration>` | Unsafe as an adoption proof. A separate SSR-only proof is possible | `no-hydration`. The server's empty/false defect stays visible. The client does not claim it. |
| Islands | Safe for the proved, matching island scope. Unsafe with unknown roots, IDs or bootstrap | `island` claims the empty/false node. `island-scope-mismatch` retains it unclaimed. These exercise core `NoHydration` / `Hydration` and `hydrate`. |
| `lazy` / environment-specific source | Unsafe with unresolved manifests, entries or readiness | `lazy-no-manifest` records the server loader error (redacted in production), a keyword fallback and then a fresh empty/false client node. `split-entry` models a resolver returning different sources. A plain client root claims the server's keyword. |
| Passed `children` | Safe with proven forwarding, placement and timing. Unsafe with an opaque consumer | `children-forwarded` keeps empty/false. `children-replaced` claims the slot's keyword node. |
| Same site with mode-dependent attribute expression or spread | Unsafe without proving the effective text | `same-node-different-text`, `spread`. The client claims the same source site's keyword node. The spread leaves it initially and writes `"false"` after a signal update. |
| `ref`, `prop:`, `attr:` | Unsafe with an unproven competing writer. Explicit `attr:` JSX is rejected | `ref`, `prop-namespace` both change empty/false to `"true" / true` on a claimed node. `attr-namespace` checks the removal diagnostic in all four compiler modes. |
| Development-dependent branch | Unsafe without checking both configurations | `dev-branch` keeps empty/false in production and claims a keyword node in development. |

The runner installs a minimal hydration bootstrap and does not execute the serialized server
scripts or model streaming, framework island scheduling, or manifest-backed lazy preloading. The
fallback twins establish what can happen in that bootstrap. Ready and fallback paths must still
be proved for the actual integration before opening the gate there.

## Adversarial checks

1. **Development.** Compiler development flags are explicit, and the probes attest the runtime
   entry using `DEV` and `isServer`. `dev-branch` would pass a production-only positive proof.
2. **Bundler and loader.** The runner selects the published Node and browser exports. The
   `split-entry` case supplies different entry sources after hypothetical resolution. It exercises
   the resulting pair through the real runtime. The proof needs actual resolution and delivery
   facts from the host, including lazy manifest/asset handling when present.
3. **Hidden imports.** Probe imports are the actual Solid runtimes and the harness logger. The
   models use no fake third-party export to select a branch. A transitive import, re-export,
   browser replacement or side-effect import can change selection, allocation or writes. An
   unknown dependency on the rendering path blocks the relevant proof.
4. **Isolation.** The runner instantiates each runtime per scenario with fresh module state and a
   restored host. The cases assert absolute phase readings, claims and selected events instead
   of relying on A/A equivalence alone.
5. **Defaults.** The harness requests hydratable SSR and DOM explicitly and attests dev/prod at
   runtime. The paired core island uses an empty ID matching this runner's root, and the differing
   ID case exercises the loss of a claim. Compiler defaults and the lint host's unknown settings
   supply no pairing, entry, branch, or row invariance.
6. **Non-vacuity.** Each twin requires a fresh observation, a server render and a hydration
   observation. Flipping the expected pre-hydration state failed each of the 30 cases in both
   builds. Substituting the wrong removal message failed all eight namespace compiler checks.
7. **Throwing code.** `errored-fallback` verifies the caught error and observes the retained
   fallback. An expression that yields a constant on normal completion can still throw or enter
   a pending path. The proof must account for effects and completion before the claim. Solid
   exposes the original caught error in development and `Internal Server Error` in production.
8. **Fix safety.** The rule has no autofix. The message suggests a different keyword because it
   intentionally changes behavior. Rewriting only the client would leave a keyword or an empty
   server value intact on an adopted node until some later write.
