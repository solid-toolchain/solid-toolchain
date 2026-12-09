# `components-return-once`

What is the rule's alone. The shared method is in [`../lint-design.md`](../lint-design.md).

## Known limits

A known limit is a report that no fact over the program's text could decide: not its types,
not what the compiler emits, not its syntax trees. The case below was proven against Solid
2.0.4 at runtime (the eval corpus, `pr2-cases.md`). The owner ruled it never provable on
2026-12-10.

### Reported, though the early return is the intended behaviour

`apps2/grabient@b50fd37d9d5b/apps/web/src/features/connect/Connect.tsx:142` tests
`untrack(() => props.page)` once and returns a different sheet. The prop does change: the
client's run of the loader replaces the server's value with `{ state: "nothing" }`. The code
keeps the server's consent sheet on purpose (its comment says so, and the advised `<Show>`
would replace the sheet with "Nothing to answer").

The same shape, an explicit `untrack` of a prop that changes, is a proven bug elsewhere:
`apps2/grabient@b50fd37d9d5b/packages/ui/src/NavLink.tsx:26`, which also carries a comment
saying it is settled once, and `kobalte/menu/menu-trigger.tsx:107`. The program's text does not
separate the two: only what the page means does. Silencing this case would need an attested
marker the owner adopts (as the compiler honours `/*@static*/`), not inference from an `untrack`
or a comment.
