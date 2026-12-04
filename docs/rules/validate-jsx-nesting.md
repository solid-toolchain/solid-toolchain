# `validate-jsx-nesting`

A Solid 2 correctness rule (`crates/solid_check/src/rules/validate_jsx_nesting.rs`),
eslint-plugin-solid's id, `error` in every preset, no options, no fix. It is the compiler's own
template validation (`solid/invalid-markup`) under the plugin's id, for the hosts that check
without compiling: `check`, `solid-check` and the language server. It decides nothing itself.

```tsx
<p><div /></p>                        // reported: it reads `<p><div></div></p>` as `<p></p><div></div><p></p>`
<a href="/"><span><a href="/b" /></span></a>   // reported
<table><tr><td /></tr></table>        // reported: the parser adds a <tbody>
<textarea>{a}{b}</textarea>           // reported where the project builds for the DOM (its markers are text there)

// Not reported:
<p>{c && <div />}</p>                 // inserted: each template is valid
<p><Comp><div /></Comp></p>           // through a component
<math><annotation-xml encoding="text/html"><div /></annotation-xml></math>  // an attribute may keep it
<table><input type="hidden" /></table>   // same
/** @jsxImportSource preact */ <p><div /></p>   // another JSX runtime
export {}; function Unused() { return <p><div /></p>; }   // no build renders it
isServer ? <i /> : <p><div /></p>     // with `generate: "ssr"`: the server build never renders it
```

## What is reported, fact by fact

| Step | Fact | What it decides |
| --- | --- | --- |
| Owner | `CheckCx::host_compiles` | a compile reports its own `solid/invalid-markup`; the rule speaks only in a check-only host, so no build shows the same problem twice |
| Verdict | `CheckCx::invalid_templates` | the templates the mode's `validate` refuses, from the emitters' own layout (`solid_compile::verdicts::layout`, lent to the rules through `solid_check::Shared::with_layout`) on the render facts' plans: the compile's own markup and parser |
| Modes | the host's `render.generate` and `render.hydratable` | every mode the project may build refuses the template: the DOM and the server when `generate` is unknown (a client app or a server-only one), each `hydratable` setting it may have. Universal and dynamic output: silent |
| JSX | `Calls::solid_jsx` | Solid's transform compiles the module's JSX: no `@jsx…` pragma, no redirected `@solidjs/web` (another runtime builds no HTML) |
| Build | `CheckCx::reach` (M) | the template root may run (`Run::possible`) in the build of one of those modes; unknown is silent |
| Attributes | the validated markup | silent when it holds `annotation-xml` or `input`, whose parse an attribute decides and the validator strips |

The message is the validator's finding: the markup it reads (tags without attributes, `#text` for
text, the mode's placeholder comments) and what the HTML parser makes of it.

## Evidence

- `crates/solid_diff/tests/checks.rs` `validate_jsx_nesting_is_the_template_validation`: on every
  JSX input (the fetched corpus too), in the four web modes, each report is a template the
  compile refuses (`invalid_templates`), at its root, quoting the compile's markup.
- `crates/solid_compile/tests/validate_jsx_nesting.rs`: reports, one owner in a transform, the
  silent cases, the modes; `crates/solid_project/tests/checks.rs`: `generate` unknown.

Follow-ups (missed reports, cost): #92.
