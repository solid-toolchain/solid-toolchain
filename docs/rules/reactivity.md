# `reactivity`

What is the rule's alone. The shared method is in [`../lint-design.md`](../lint-design.md).

## Known limits

A known limit is a report (or a report left out) that no fact over the program's text could
decide: not its types, not what the compiler emits, not its syntax trees. Every case below was
proven against Solid 2.0.4 at runtime (the eval corpus, `pr2-cases.md`). The rule's result there
is the one it keeps. The owner ruled each of them never provable on 2026-12-10.

An exported component that nothing renders (no site in its module, no importer's tag) keeps
its report: no site says how it is rendered (owner decision 5, ruled 2026-12-10).

### Reported, though the snapshot never shows a stale value: equality of persisted data

`converted/boltz-web-app/src/status/InvoiceSet.tsx:39`, `SwapCreated.tsx:48` and
`TransactionConfirmed.tsx:1229, 1243, 1254, 1267` capture fields of `swap()`
(`gasAbstraction`, `finalReceive`). The signal is written while these components are mounted,
and one of its writers is `loadSwap` (`pages/Pay.tsx:172`):
`setSwap(await getSwap(id))`. Here `getSwap` is `swapsForage.getItem(id)` (localforage over
IndexedDB, `context/Global.tsx:405`). The snapshot stays right only if the record read back has
the same fields as the one captured.

That record lives outside the program. Another tab, an earlier session, a migration or the user
(through devtools) may have written it. No fact over this program's code fixes what the store
returns, so the capture is reported. The rule cannot prove that the stored and in-memory values
are equal.

### Left out, though the snapshot is a bug: which seed is meant to follow its prop

- `apps2/synkopa@7131e68d5d3b/ui/src/ui/Menu.tsx:92` (`props.x` and `props.y`) and `:94`
  (`fit()` reading them). `createSignal({ x: props.x, y: props.y })` is Solid's initial-value
  seed. It is a bug here only because the app moves an open menu in place: a store merge into
  the same `U.menu`, under a keyed `<Show>` that keeps the component.
- `projects/kobalte@e3b569723e10/packages/core/src/menu/menu-trigger.tsx:107`. An
  `untrack(() => …)` check seeds the menubar's roving tab stop once. It is wrong only against the
  menubar's own invariant, and only when its public `value` prop changes.
- `projects/solid-primitives@94c849d5292a/packages/analytics/src/context.ts:25`.
  `createAnalytics(props.plugins, …)` captures the prop once. That is a bug if `plugins` is the
  provider's main input, and the intended capture of an option if it is configuration (ruling 1).

In each case, facts can prove the prop changes while the component lives. They cannot prove that
the value read once was meant to follow it. Code of the same shape is correct elsewhere: an
initial value, an option read at setup, a deliberate `untrack`. Reporting every seed whose prop
can change would report those too. The difference is the API's or the app's intent, and no
program fact states intent (an explicit `untrack` does not: `NavLink.tsx:26` uses one and is a
proven bug).
