<!-- solid/validate-jsx-nesting: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/validate-jsx-nesting` | a template the web output's `validate` refuses (`solid/invalid-markup`: the HTML parser does not keep its markup as written), the compiler's own verdict renamed (`CheckCx::invalid_templates`, the emitters' layout lent by `solid_compile`), only in a check-only host (`CheckCx::host_compiles`), where every web mode the host may build refuses it (`render.generate`, `render.hydratable`), Solid's transform compiles the module's JSX (`Calls::solid_jsx`) and a build may render it (`reach`, `Run::possible`); the markup validated with the attributes that decide a parse (`solid_html::validate::decided_attributes`: `annotation-xml`'s `encoding`, a `font`'s `color`/`face`/`size`, an `input`'s `type="hidden"`), which the compile's validator drops; on the server, not where a value is written inside such a tag. [`docs/rules/validate-jsx-nesting.md`](../../docs/rules/validate-jsx-nesting.md) | none |

## check-readme-facts

- `validate-jsx-nesting`: the JSX facts' pre-filter (`JsxFacts::may_restructure`), the template verdicts (`invalid_templates`, the render facts' plans laid out once per mode), the host's modes and `compiles`; for a refused template only, the call graph's `solid_jsx` and the mode facts (`reach`).

## compiler-readme

| `solid/validate-jsx-nesting` | the compiler's own template validation (`solid/invalid-markup`) under the plugin's id, in the hosts that check without compiling (`check`, `solid-check`, the language server): a template the HTML parser does not keep as written (`<p><div/></p>`, `<a>` in `<a>`, `<tr>` straight in `<table>`), refused by every web mode the project may build, its markup read with the attributes that decide a parse (`annotation-xml`'s `encoding`, `<font color>` in SVG, `<input type="hidden">` in a table), which the compile's own validation drops; silent in a transform (the compile reports it), for universal and dynamic output, and for inserted elements; no fix |

## architecture

- `solid/validate-jsx-nesting`: the compiler's template verdict renamed (FACTS.md V). The
  templates each web mode's `validate` refuses (`CheckCx::invalid_templates`: the emitters'
  layout, `solid_compile::verdicts::layout`, lent through `Shared::with_layout`, on the render
  facts' plans), reported only in a check-only host (`CheckCx::host_compiles`), where every
  mode the host may build refuses it, Solid compiles the JSX (`Calls::solid_jsx`) and a build
  may render it (`CheckCx::reach`); the markup is validated with the attributes that decide a
  parse (`solid_html::validate::decided_attributes`, `solid_emit_dom::Template::decided`,
  `SsrEmitter::deciding`), which the compile's validator drops. A tag-level pre-filter
  in the JSX facts (`JsxFacts::may_restructure`: HTML nesting, SVG content and raw text, each
  within its template) skips a module whose templates certainly round-trip. No fix (`docs/rules/validate-jsx-nesting.md`).

## lint-design-status

✅ shipped, the compiler's verdict renamed (`CheckCx::invalid_templates`: the templates each web mode's `validate` refuses, from the emitters' own layout; in check-only hosts only, `CheckCx::host_compiles`; every mode the host may build refuses it, a build may render it (M); the attributes that decide a parse read)

## lint-design-plan

inserted elements (`<p>{c && <div/>}</p>`), through components: see [`docs/rules/validate-jsx-nesting.md`](rules/validate-jsx-nesting.md)

## lint-comparison

- [`validate-jsx-nesting`](../rules/validate-jsx-nesting.md): the compile's template validation, renamed, in check-only hosts
