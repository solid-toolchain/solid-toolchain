<!-- solid/event-handlers: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/event-handlers` | on a native element the DOM or SSR output lays out, by the compiler's event rule (`on` and an upper-case letter is a listener for the rest lowercased; anything else an attribute): a function or Solid's bound `[fn, data]` written as `onclick={...}` (an attribute: its source text, never run), any lower-case `on…` name (a declared event or a React spelling fixed to its handler; `once`, `only`, `onfoobar` with no fix, not on a custom element); React's `onDoubleClick` and `on<Event>Capture` (events no browser fires; not on a custom element); a constant (`"code"`, a number, `true`) bound as a listener because the element has a spread (throws). Only where TypeScript accepts it (`TypeScope`): a file it does not check, an object literal spread's props it does not check, or, asked (`Ask::Any`, a gate), an element whose one spread is `any` | `onClick` (Solid's declared spelling, else the event capitalized), `onDblClick`, `onclick` for the constant; none for a capture spelling, onto a name the element has, next to a spread that is no object literal (it may carry the handler), for a name that is no declared event, or for SVG `onbegin`/`onend`/`onrepeat` |

## check-readme-facts

- `event-handlers`: the compiler's event rule and element paths (`solid_semantic::events`: `binding`, `attribute_path`, `Value`, the declared names, React spellings), origins (functions), the file's type scope (`TypeScope`, the coverage fact); types (`Ask::Any`) for a spread in a checked file.

## compiler-readme

| `solid/event-handlers` | `onclick={fn}` on a native element (Solid 2 writes it as an attribute: it never runs), React's `onDoubleClick`/`onClickCapture`, a constant bound as a listener next to a spread; only where TypeScript does not check it; fixes: `onClick`, `onDblClick`, `onclick` (none next to a `{...spread}` that may carry the handler; none for an undeclared `onfoobar={fn}`, reported too) |

## architecture

- `solid/event-handlers` (rule: event-handlers): an attribute named like an event handler that
  Solid 2 does not bind as one or binds to an event no browser fires, from the compiler's own
  event rule (`solid_semantic::events`, `jsx::is_event_name`): a function written as
  `onclick={fn}` (an attribute: its source text, never run; fix `onClick`; a declared event's
  name or a React spelling; `once`/`only`/`onfoobar` with no fix, not on a custom element), React's `onDoubleClick` (fix
  `onDblClick`) and `on<Event>Capture` (no fix), a constant bound as a listener because the
  element has a spread (`{...rest} onClick="code"`: throws, unless a later spread supplies it;
  fix `onclick`). No fix next to a spread that is no object literal (it may carry the handler)
  nor for SVG `onbegin`/`onend`/`onrepeat` (the browser fires `endEvent`). Only where TypeScript does not check the attribute (D12, `TypeScope`: unchecked
  JavaScript, `// @ts-nocheck`; an object literal spread's undeclared props; an element whose
  one spread is `any`, asked with the `Ask::Any` gate).

## lint-design-status

✅ shipped (scoped to what TypeScript accepts: unchecked JavaScript, object literal spreads, `any` spreads; behaviour-identical forms not reported)

## lint-design-plan

—

## lint-comparison

- [`event-handlers`](../rules/event-handlers.md): what TypeScript leaves, decided by the compiler's event rule
