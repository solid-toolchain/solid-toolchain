# `validate-jsx-nesting`

A Solid 2 correctness rule (`crates/solid_check/src/rules/validate_jsx_nesting.rs`),
eslint-plugin-solid's id, `error` in every preset, no options, no fix. It is the compiler's own
template validation (`solid/invalid-markup`) under the plugin's id, for the hosts that check
without compiling: `check`, `solid-check` and the language server, with the attributes that
decide a parse read (below). It decides nothing itself.

```tsx
<p><div /></p>                        // reported: it reads `<p><div></div></p>` as `<p></p><div></div><p></p>`
<a href="/"><span><a href="/b" /></span></a>   // reported
<table><tr><td /></tr></table>        // reported: the parser adds a <tbody>
<textarea>{a}{b}</textarea>           // reported where the project builds for the DOM (its markers are text there)
<math><annotation-xml encoding="text/html"><a href="/1"><a href="/2" /></a></annotation-xml></math>  // reported: an HTML integration point splits the <a>s
<svg><font color="red"><a href="/1"><a href="/2" /></a></font></svg>   // reported: <font color> leaves SVG (the module throws)
<math><annotation-xml><svg><title><a href="/1"><a href="/2" /></a></title></svg></annotation-xml></math>  // reported

// Not reported:
<p>{c && <div />}</p>                 // inserted: each template is valid
<p><Comp><div /></Comp></p>           // through a component
<math><annotation-xml encoding="text/html"><div /></annotation-xml></math>  // the attribute keeps it
<table><input type="hidden" /></table>   // same
<math><annotation-xml encoding={e}>…</annotation-xml></math>  // on the server: the value renders into the markup, not known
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
| Attributes | `solid_html::validate::decided_attributes` | the compile's validator reads tags without attributes, as the official compiler does; the layout the rule reads keeps the attributes that decide how the parser builds their element: `annotation-xml`'s `encoding` (`text/html` or `application/xhtml+xml`, ASCII case-insensitive: an HTML integration point), a `font`'s `color`, `face` or `size` (it leaves SVG and MathML content), an `input`'s `type="hidden"` (kept in a table). Read by the HTML tokenizer from the open tag the template (`solid_emit_dom::Template::decided`: what `template()` parses; a value written at runtime is set after the parse) or the server (`SsrEmitter::deciding`) writes; on the server, a template with a spread or a value of a deciding attribute (`type`, `encoding`, `color`, `face`, `size`) written inside such a tag is left out (what it renders is not known); a value of any other attribute there (`title`, `value`, ...) decides nothing and is read through (review-a) |

The message is the validator's finding: the markup it reads (tags without attributes but those
that decide a parse, `#text` for text, the mode's placeholder comments) and what the HTML parser
makes of it.

A report on a template that holds such an attribute may be one every compile accepts (the
official compiler's validator drops attributes too): eslint-plugin-solid's invalid #15, #18 and
#19, where the browser builds another tree (#18's module throws as it walks it). TypeScript
reports `Encoding` (TS2322) and `<font>` (TS2339) in a file it checks; the parse is wrong all the
same, so the rule does not ask it.

## Evidence

- `crates/solid_diff/tests/checks.rs` `validate_jsx_nesting_is_the_template_validation`: on every
  JSX input (the fetched corpus too), in the four web modes, each report is a template the
  compile refuses (`invalid_templates`), at its root, quoting the compile's markup.
- `crates/solid_compile/tests/validate_jsx_nesting.rs`: reports, one owner in a transform, the
  silent cases, the modes, the attributes that decide a parse
  (`the_attributes_that_decide_a_parse`); `crates/solid_project/tests/checks.rs`: `generate`
  unknown.
- `crates/solid_equiv/tests/validate_jsx_nesting.rs`: the silent probes run in the client and
  the hydrating client keep the nesting; the attribute-decided reports (`Rebuilt`) compile in
  every mode and neither the client nor the server's parsed markup keeps it, or the module
  throws.

Follow-ups (missed reports, cost): #92.
