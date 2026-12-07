// The recall map's bug library: one minimal, unquestionable instance of each rule's bug class
// (`SNIPPETS`), and the places a seeder puts it (`POSITIONS`). See README.md.
//
// A snippet gives, with `P` standing for the props parameter of the component the bug lives in:
// - `inner`: statements of that component's body; `jsx`: markup it renders (may use `inner`'s
//   names); `module`: module-level code; `imports`;
// - `driver`: `{ host, jsx, props }` when the bug needs a changing prop from a parent: the
//   host's statements and markup that change it, and the attributes passed to the seeded child.
//   Such a snippet runs only where a parent renders the seeded child (the child positions).
// - `params`: the seeded child's parameter list (default `props: any`).
// - `action`: a statement that is the bug when it runs in a callback (timer, microtask,
//   handler positions); `inner` then declares what it needs.
// - `kind`: "body" (inner + jsx), "jsx" (jsx only), "module" (module + optional inner/jsx).

const S = (names) => `import { ${names.map((n) => n).join(", ")} } from "solid-js";`;
const W = (names) => `import { ${names.join(", ")} } from "@solidjs/web";`;

const P = (text, props) => text.replaceAll("P.", `${props}.`);

export const SNIPPETS = [
  {
    id: "signal-snapshot",
    rule: "solid/reactivity",
    kind: "body",
    imports: [S(["createSignal as __createSignal"])],
    inner: `const [__n, __setN] = __createSignal(0);\nconst __snap = __n();`,
    jsx: `<button onClick={() => __setN(__n() + 1)}>{__snap}</button>`,
  },
  {
    id: "prop-snapshot",
    rule: "solid/reactivity",
    kind: "body",
    childOnly: true,
    imports: [S(["createSignal as __createSignal"])],
    driver: {
      host: `const [__d, __setD] = __createSignal("a");`,
      jsx: `<button onClick={() => __setD("b")}>d</button>`,
      props: `label={__d()}`,
    },
    inner: `const __label = P.label;`,
    jsx: `<span>{__label}</span>`,
  },
  {
    id: "destructured-props",
    rule: "solid/no-destructure",
    kind: "body",
    childOnly: true,
    imports: [S(["createSignal as __createSignal"])],
    driver: {
      host: `const [__d, __setD] = __createSignal("a");`,
      jsx: `<button onClick={() => __setD("b")}>d</button>`,
      props: `label={__d()}`,
    },
    params: `{ label }: any`,
    inner: ``,
    jsx: `<span>{label}</span>`,
  },
  {
    id: "early-return-signal",
    rule: "solid/components-return-once",
    kind: "body",
    imports: [S(["createSignal as __createSignal"])],
    inner: `const [__hidden, __setHidden] = __createSignal(false);\nsetTimeout(() => __setHidden(true), 10);\nif (__hidden()) return null;`,
    jsx: ``,
  },
  {
    id: "early-return-prop",
    rule: "solid/components-return-once",
    kind: "body",
    childOnly: true,
    imports: [S(["createSignal as __createSignal"])],
    driver: {
      host: `const [__d, __setD] = __createSignal(false);`,
      jsx: `<button onClick={() => __setD(true)}>d</button>`,
      props: `hidden={__d()}`,
    },
    inner: `if (P.hidden) return null;`,
    jsx: `<span>shown</span>`,
  },
  {
    id: "setup-write",
    rule: "solid/no-write-in-pure-computation",
    kind: "body",
    imports: [S(["createSignal as __createSignal"])],
    inner: `const [__w, __setW] = __createSignal(0);\n__setW(1);`,
    jsx: `<span>{__w()}</span>`,
  },
  {
    id: "memo-write",
    rule: "solid/no-write-in-pure-computation",
    kind: "body",
    imports: [S(["createSignal as __createSignal", "createMemo as __createMemo"])],
    inner: `const [__w, __setW] = __createSignal(0);\nconst __m = __createMemo(() => { __setW(2); return 1; });`,
    jsx: `<span>{__m()}{__w()}</span>`,
  },
  {
    id: "single-arg-effect",
    rule: "solid/no-single-arg-create-effect",
    kind: "body",
    imports: [S(["createEffect as __createEffect"])],
    inner: `__createEffect(() => { console.log("seed"); });`,
    jsx: ``,
  },
  {
    id: "store-write-in-timer",
    rule: "solid/no-store-mutation-outside-setter",
    kind: "body",
    imports: [S(["createStore as __createStore"])],
    inner: `const [__st] = __createStore({ n: 0 });\nsetTimeout(() => { __st.n = 1; }, 0);`,
    baseInner: `const [__st] = __createStore({ n: 0 });`,
    action: `__st.n = 1;`,
    jsx: `<span>{__st.n}</span>`,
  },
  {
    id: "never-written-signal",
    rule: "solid/no-unused-signal",
    kind: "body",
    imports: [S(["createSignal as __createSignal"])],
    inner: `const [__u] = __createSignal(1);`,
    jsx: `<span>{__u()}</span>`,
  },
  {
    id: "unassigned-let",
    rule: "solid/no-unassigned-vars",
    kind: "body",
    imports: [],
    inner: `let __x: string | undefined;`,
    jsx: `<span>{__x}</span>`,
  },
  {
    id: "module-signal-written-in-render",
    rule: "solid/no-module-scope-reactive-primitive",
    kind: "module",
    imports: [S(["createSignal as __createSignal"])],
    module: `const [__g, __setG] = __createSignal(0);`,
    inner: `__setG(__g() + 1);`,
    jsx: `<span>{__g()}</span>`,
  },
  {
    id: "module-signal-prop-write",
    rule: "solid/no-module-scope-reactive-primitive",
    kind: "module",
    childOnly: true,
    imports: [S(["createSignal as __createSignal"])],
    module: `const [__g, __setG] = __createSignal<string | null>(null);`,
    driver: { host: ``, jsx: ``, props: `user={String(Math.random())}` },
    inner: `__setG(P.user);`,
    jsx: `<span>{__g()}</span>`,
  },
  {
    id: "server-fn-document",
    rule: "solid/no-browser-globals-in-server-function",
    kind: "module",
    imports: [],
    module: `async function __serverTitle() {\n  "use server";\n  return document.title;\n}`,
    inner: ``,
    jsx: `<button onClick={() => __serverTitle()}>t</button>`,
  },
  {
    id: "server-fn-capture",
    rule: "solid/no-invalid-server-capture",
    kind: "body",
    imports: [],
    inner: `const __local = String(Math.random());\nconst __sf = async () => {\n  "use server";\n  return __local;\n};`,
    jsx: `<button onClick={() => __sf()}>s</button>`,
  },
  {
    id: "server-fn-sync",
    rule: "solid/require-async-server-function",
    kind: "module",
    imports: [],
    module: `function __syncServer() {\n  "use server";\n  return 1;\n}`,
    inner: ``,
    jsx: `<button onClick={() => console.log(__syncServer())}>s</button>`,
  },
  {
    id: "server-directive-late",
    rule: "solid/valid-use-server",
    kind: "module",
    imports: [],
    module: `async function __lateServer() {\n  const a = 1;\n  "use server";\n  return a;\n}`,
    inner: ``,
    jsx: `<button onClick={() => __lateServer()}>s</button>`,
  },
  { id: "classlist", rule: "solid/removed-api", kind: "jsx", imports: [], jsx: `<div classList={{ seed: true }} />` },
  { id: "lowercase-handler", rule: "solid/event-handlers", kind: "jsx", imports: [], jsx: `<div onclick={() => console.log("seed")} />` },
  { id: "script-url", rule: "solid/jsx-no-script-url", kind: "jsx", imports: [], jsx: `<a href="javascript:alert(1)">seed</a>` },
  { id: "innerhtml-children", rule: "solid/no-innerhtml", kind: "jsx", imports: [], jsx: `<div innerHTML="<b>seed</b>"><span>dropped</span></div>` },
  { id: "innerhtml-location", rule: "solid/no-innerhtml", kind: "jsx", imports: [], jsx: `<div innerHTML={decodeURIComponent(location.hash)} />` },
  { id: "draggable-true", rule: "solid/no-boolean-enumerated-attribute", kind: "jsx", imports: [], jsx: `<div draggable={true} />` },
  { id: "classname", rule: "solid/no-react-specific-props", kind: "jsx", imports: [], jsx: `<div className="seed" />` },
  {
    id: "changing-map",
    rule: "solid/prefer-for",
    kind: "body",
    imports: [S(["createSignal as __createSignal"])],
    inner: `const [__items, __setItems] = __createSignal([1, 2]);`,
    jsx: `<ul onClick={() => __setItems([...__items(), 3])}>{__items().map((i) => <li><input value={i} /></li>)}</ul>`,
  },
  {
    id: "string-class",
    rule: "solid/prefer-structured-class",
    kind: "body",
    imports: [S(["createSignal as __createSignal"])],
    inner: `const [__on, __setOn] = __createSignal(false);`,
    jsx: `<div class={"seed " + (__on() ? "on" : "")} onClick={() => __setOn(!__on())} />`,
  },
  { id: "empty-closing", rule: "solid/self-closing-comp", kind: "jsx", imports: [], jsx: `<div class="seed"></div>` },
  { id: "camel-style", rule: "solid/style-prop", kind: "jsx", imports: [], jsx: `<div style={{ fontSize: "12px" }} />` },
  { id: "p-div", rule: "solid/validate-jsx-nesting", kind: "jsx", imports: [], jsx: `<p><div>seed</div></p>` },
  {
    id: "accessor-attr",
    rule: "solid/no-accessor-as-prop",
    kind: "body",
    imports: [S(["createSignal as __createSignal"])],
    inner: `const [__t] = __createSignal("seed");`,
    jsx: `<div title={__t as any} />`,
  },
  {
    id: "keyed-default",
    rule: "solid/no-restated-default-options",
    kind: "body",
    imports: [S(["createSignal as __createSignal", "For as __ForK"])],
    inner: `const [__ks] = __createSignal([1]);`,
    jsx: `<__ForK each={__ks()} keyed>{(k) => <i>{k}</i>}</__ForK>`,
  },
];

const SEED = "__Seed";
const childTag = (snippet) => `<${SEED} ${snippet.driver?.props ?? ""} />`;
const childModule = (snippet, exported) => {
  const params = snippet.params ?? "props: any";
  const inner = P(snippet.inner ?? "", "props");
  return `${exported ? "export " : ""}function ${SEED}(${params}) {\n${inner}\nreturn <div>${snippet.jsx ?? ""}</div>;\n}`;
};
const hostParts = (snippet) => ({
  host: snippet.driver?.host ?? "",
  jsx: snippet.driver?.jsx ?? "",
});
// A position that renders the seeded child inside `wrap(tag)`.
const childPosition = (name, wrap, extra = {}) => ({
  name,
  imports: extra.imports,
  needs: extra.needs,
  plan(ctx, _body, snippet) {
    if (snippet.kind === "module" && snippet.module) {
      // module-level bug code stays at module level; the child renders what uses it
    }
    const h = hostParts(snippet);
    const module = [snippet.kind === "module" ? snippet.module : null, extra.module, childModule(snippet, extra.exported)]
      .filter(Boolean)
      .join("\n");
    if (extra.exported) {
      // Nothing renders it.
      return { module, stmt: h.host || null, jsx: h.jsx || null };
    }
    return {
      module,
      stmt: [h.host, extra.host].filter(Boolean).join("\n") || null,
      jsx: `${h.jsx}${wrap(childTag(snippet), ctx)}`,
    };
  },
});

export const POSITIONS = [
  {
    name: "top",
    plan(ctx, _b, snippet) {
      if (snippet.childOnly) return null;
      return {
        module: snippet.kind === "module" ? snippet.module : null,
        stmt: snippet.kind === "jsx" ? null : P(snippet.inner ?? "", ctx.props) || null,
        jsx: snippet.jsx || null,
      };
    },
  },
  {
    name: "after-call",
    plan(ctx, _b, snippet) {
      if (snippet.childOnly || snippet.kind === "jsx") return null;
      return {
        module: snippet.kind === "module" ? snippet.module : null,
        stmt: P(snippet.inner ?? "", ctx.props) || "void 0;",
        stmtAfterFirstCall: true,
        jsx: snippet.jsx || null,
      };
    },
  },
  {
    name: "module-await",
    plan(ctx, _b, snippet) {
      if (snippet.childOnly) return null;
      return {
        module: [snippet.kind === "module" ? snippet.module : null, "await Promise.resolve();"].filter(Boolean).join("\n"),
        stmt: snippet.kind === "jsx" ? null : P(snippet.inner ?? "", ctx.props) || null,
        jsx: snippet.jsx || null,
      };
    },
  },
  childPosition("child", (tag) => tag),
  childPosition(
    "show",
    (tag) => `<__Show when={__open()}>${tag}</__Show><button onClick={() => __setOpen(true)}>o</button>`,
    {
      imports: [S(["Show as __Show", "createSignal as __createSignalShow"])],
      host: `const [__open, __setOpen] = __createSignalShow(false);`,
    },
  ),
  childPosition(
    "for",
    (tag) => `<__For each={__rows()}>{() => ${tag}}</__For><button onClick={() => __setRows([1, 2])}>r</button>`,
    {
      imports: [S(["For as __For", "createSignal as __createSignalFor"])],
      host: `const [__rows, __setRows] = __createSignalFor([1]);`,
    },
  ),
  childPosition(
    "and",
    (tag) => `{__open2() && ${tag}}<button onClick={() => __setOpen2(true)}>o</button>`,
    {
      imports: [S(["createSignal as __createSignalAnd"])],
      host: `const [__open2, __setOpen2] = __createSignalAnd(true);`,
    },
  ),
  childPosition("wrapper", (tag, ctx) => `<${ctx.importedTag}>${tag}</${ctx.importedTag}>`, {
    needs: (ctx) => ctx.importedTag != null,
  }),
  childPosition("provider", (tag) => `<__SeedCtx value={1}>${tag}</__SeedCtx>`, {
    imports: [S(["createContext as __createContext"])],
    module: `const __SeedCtx = __createContext(0);`,
  }),
  childPosition("not-server", (tag) => `{!__isServer ? ${tag} : null}`, {
    imports: [W(["isServer as __isServer"])],
  }),
  childPosition("exported-unrendered", (tag) => tag, { exported: true }),
  {
    name: "helper",
    plan(ctx, _b, snippet) {
      if (snippet.childOnly || snippet.kind === "jsx" || !snippet.inner) return null;
      // The bug's statements in a hook-like helper the component calls.
      return {
        module: [snippet.kind === "module" ? snippet.module : null,
          `function __useSeed() {\n${P(snippet.inner, "undefined as any")}\nreturn {${(snippet.helperReturns ?? helperNames(snippet)).join(", ")}};\n}`]
          .filter(Boolean).join("\n"),
        stmt: `const {${helperNames(snippet).join(", ")}} = __useSeed();`,
        jsx: snippet.jsx || null,
      };
    },
  },
  ...["timer", "microtask", "handler"].map((name) => ({
    name,
    plan(ctx, _b, snippet) {
      if (!snippet.action) return null;
      const inner = P(snippet.baseInner ?? snippet.inner ?? "", ctx.props);
      if (name === "handler")
        return { stmt: inner, jsx: `${snippet.jsx}<button onClick={() => { ${snippet.action} }}>a</button>` };
      const call = name === "timer" ? `setTimeout(() => { ${snippet.action} }, 0);` : `queueMicrotask(() => { ${snippet.action} });`;
      return { stmt: `${inner}\n${call}`, jsx: snippet.jsx || null };
    },
  })),
];

// The names `inner` declares that `jsx` uses (for the helper position).
function helperNames(snippet) {
  const names = new Set();
  for (const m of (snippet.inner ?? "").matchAll(/(?:const|let)\s+(?:\[([^\]]*)\]|([A-Za-z_$][\w$]*))/g)) {
    const list = m[1] ? m[1].split(",") : [m[2]];
    for (const n of list) if (n.trim()) names.add(n.trim());
  }
  return [...names].filter((n) => (snippet.jsx ?? "").includes(n) || (snippet.action ?? "").includes(n));
}
