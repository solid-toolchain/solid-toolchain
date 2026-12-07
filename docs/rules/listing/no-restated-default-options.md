<!-- solid/no-restated-default-options: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-restated-default-options` | an option or prop passed the value Solid 2.0.4 uses without it (`solid_semantic::defaults`: `ownedWrite: false` on `createSignal`/`createOptimistic`; `lazy`/`sync`/`transparent: false` on `createMemo`; `defer`/`schedule`/`sync`/`transparent: false` on `createEffect`/`createRenderEffect`; `keyed: true` on `mapArray`; `keyed` on `<For>`, `keyed={false}` on `<Show>`), written as a boolean literal, `as const` on one, or `!0`/`!1` (`defaults::literal`: what TypeScript accepts there and runs nothing), on a proven primitive call (`Calls::primitive`) or a proven Solid component (`Calls::component`), no host alias that may apply to Solid (the call graph is built with `CheckCx::solid_host`); the prop the component's only entry of its name with no spread or `__proto__` (`Render::component_props`), the option defined once in the options argument's object literal, of known keys with no spread or `__proto__`, whose other properties can observe no receiver (`defaults::restated` over `CheckCx::keys`: no accessor, no method, each value a literal, a template or an arrow function); in a module that leaves `Object.prototype` intact (F4's `Builtin::ObjectProto`); `<Show>`'s only where `lowerShow`'s verdict is the same without it (`CheckCx::show_lowering`); not where TypeScript reports TS2322/TS2353/TS2769 on the span when asked (`report_unless_rejected`). Not `<Match>` (its props are handed out), not an unbound built-in (the configured runtime's). `docs/rules/no-restated-default-options.md` | the attribute (`fix::remove_attribute`), the property and its comma (`fix::remove_property`), or the whole options argument when it is the only option (`fix::remove_argument`); none over a comment that means something |

## check-readme-facts

- `no-restated-default-options`: the call graph (`Calls::primitive`, `Calls::component`, built with the host's aliases), Solid 2.0.4's defaults and the options fact (`solid_semantic::defaults`, `defaults::restated`), the keys (`keys`), F4 (`intrinsics`, `Builtin::ObjectProto`), the `<Show>` lowering (`show_lowering`), the component props (`Render::component_props`, for a candidate prop only), the comments (`fix::remove_*`); types (`Ask::Rejected`) for each report.

## compiler-readme

| `solid/no-restated-default-options` | an option or prop passed Solid 2.0.4's default: `<For keyed>`, `<Show keyed={false}>` (where `lowerShow` decides the same without it), `createMemo(fn, { lazy: false })`, `createEffect(c, e, { defer: false })`, `createSignal(v, { ownedWrite: false })`, `mapArray(l, f, { keyed: true })`, ...; fix: remove it (the same behaviour) |

## architecture

- `solid/no-restated-default-options` (style): an option or prop passed the value Solid 2.0.4
  uses without it, from one table (`solid_semantic::defaults`: primitive options read by their
  truth, `mapArray`'s and `<For>`'s `keyed: true`, `<Show>`'s `keyed={false}` where
  `lowerShow`'s verdict is the same without it), on a proven primitive call or Solid component
  (`Calls::primitive`, `Calls::component`, built with the host's aliases: none that may apply
  to Solid), nothing that can observe the options object (`defaults::restated`), `Object.prototype`
  intact in the module (F4's `Builtin::ObjectProto`), written as a literal
  TypeScript accepts there (`defaults::literal`), nothing else supplying it (the component's
  props, `ComponentProps`; the options object's keys, `values::keys`), not where TypeScript
  reports the span (TS2322/TS2353/TS2769, asked). Fixed by the comments fact's removals
  (`fix::remove_attribute`, `remove_property`, `remove_argument`), declared to the fix check
  as the same behaviour. On the shared walk (`Check::jsx_whole_element`, `Check::call`).

## lint-design-status

✅ shipped, widened and narrowed (Solid 2.0.4's defaults table, `solid_semantic::defaults`: `<For keyed>`, `<Show keyed={false}>` where `lowerShow` decides the same, and primitive options such as `createMemo(fn, { lazy: false })`; literal forms TypeScript accepts; fixes held to Solid 2.0.4 by the fix check)

## lint-design-plan

`<Match>`, an unbound built-in, options read by presence: see [`docs/rules/no-restated-default-options.md`](rules/no-restated-default-options.md)

## lint-comparison

- [`no-restated-default-options`](../rules/no-restated-default-options.md): Solid 2.0.4's defaults table, props and primitive options; fixes held to Solid 2.0.4
