<!-- solid/jsx-no-script-url: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/jsx-no-script-url` | on a native element a web renderer lays out, decided from facts (`docs/rules/jsx-no-script-url.md`): in a build where the element lands (`CheckCx::lands`, #230: in its function's result (returned, through `?:`, `||`, `??`, the right of `&&`, an array, a sequence's last, native children, or a `const` read there), `Run::Runs` from an entry, an exported function, through render sites and direct calls in their function's result only; no data, environment or component condition, no callback) and the dead-code fact does not prove never builds it (`CheckCx::dead`, ruling M; a forwarded site's too) and the mode emits, an attribute that is the URL sink's winner with nothing else on the element that may write it but a `ref` (`Render::writers`), in a namespace that makes it a URL (`Render::namespace`, the catalog `solid_html::url`), whose value is a `javascript:` URL as the WHATWG parser reads it: the compiler's folded text (parsed as markup), or a result leaf the constants know (`print`) or whose known start decides the scheme (`Values::prefix`); not a fold that rests on a replaceable built-in; nothing when another JSX transform may compile the module (`Calls::solid_jsx`). In a checked file only the spellings Solid's JSX types declare, written once, through the TS2322 gate (`report_unless_rejected` for a value TypeScript types `string` by construction, else `report_where_accepted`), and only a value whose every leaf is written in the element or read from a local `const` whose value is written in its declaration (`CheckCx::literal_const`); one read from a `const` with no comment before or inside its declaration, or with a TypeScript wrapper or a comment anywhere in the attribute, only where TypeScript reports nothing from the attribute through the declarators (`report_where_unreported`, #244) | none |

## check-readme-facts

- `jsx-no-script-url`: landing (`CheckCx::lands`, #230: mode reach, the call graph's render sites and direct calls), the dead-code fact (`CheckCx::dead`, ruling M, per build), the render facts' writers, writes, emission and namespaces (planned on first use, after a cheap literal gate), the printed text (`print`), the constants' result leaves and known starts (`Values::each_leaf`, `Values::prefix`, `relies_on_builtins`), the call graph's JSX identity (`Calls::solid_jsx`), the coverage fact and types (`Ask::Rejected`, both forms; `Ask::Reported` from the attribute through the local `const`s a value is read from, `CheckCx::literal_const`, #244); for a prop a component forwards unchanged (#80 item 1), reported at the render site: `renders_alone`, `prop_written_by` (C1's `PropConstancy::writers`), `props_forwarded` (`cx/forwarded.rs`: every use of the parameter a JSX container's whole `props.key`), the site and the sink each running whenever their function's body does (`Run::Runs`), the site's value written in the element (a string attribute, a literal or a template of literals), types (`report_where_unreported` over the site's element; no generic or overloaded component).

## compiler-readme

| `solid/jsx-no-script-url` | a `javascript:` URL, as the URL parser reads it, that a native element's own attributes leave in a URL attribute (`<a href>`, `<form action>`, `<button formaction>`, `<iframe src>`, SVG's `href`, their `prop:` forms) in a build where it lands (in what a function returns, never under a condition left undecided, a component's children or a callback, never built and dropped, #230; never where the facts prove it is never built): a string, a constant, or a value whose known start decides the scheme (`` `javascript:${code}` ``); a component's prop only as a string written at the render site that the component forwards unchanged and unconditionally; not an import (where TypeScript checks the file: a local `const` only, and only where TypeScript reports nothing at its declaration), a dynamic value, an element with a spread or two writers of the URL; nothing TypeScript rejects; no fix (see `docs/rules/jsx-no-script-url.md`) |

## architecture

- `solid/jsx-no-script-url` (security): on a native element a web renderer lays out, a
  `javascript:` URL (the WHATWG parser's scheme) that the element's own attributes leave in a
  URL sink (`solid_html::url`, by the render facts' namespace per mode) in a build where it
  lands (#230) and the dead-code fact does not prove never builds it; the value from
  the compiler's folded text, the printed text of a constant, or the constants' known start
  (`Values::prefix`). No fix; nothing TypeScript rejects; a component's prop only as a string
  written at the site, forwarded unchanged and unconditionally; not an imported constant.

## lint-design-status

✅ shipped, native elements (a `javascript:` URL the element's own attributes leave in a URL sink, per build: mode reach, the dead-code fact, the writers, the namespace fact, the printed text and the constants' known starts; nothing TypeScript rejects; no fix) and a string written at a component's render site that the component forwards unchanged to such a sink

## lint-design-plan

a component's prop not written at the site or not forwarded unchanged, an imported constant, a spread, two writers of the URL: see [`docs/rules/jsx-no-script-url.md`](rules/jsx-no-script-url.md)
