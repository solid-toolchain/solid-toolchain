// The recall map's seeder (scripts/recall-map/README.md): injects one minimal, unquestionable
// instance of a rule's bug class into a copy of a real corpus component, at one position, and
// records where. Measurement only: nothing here changes a rule.
//
//   node scripts/recall-map/seed.mjs <corpus dir> <out dir> [--per-rule N] [--seed S]
//
// Writes <out>/seeds/<rule>/<position>/<n>__<corpus file name>.tsx and <out>/manifest.json
// (one entry per seeded file: rule, position, corpus path, the bug's byte range).
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { SNIPPETS, POSITIONS } from "./snippets.mjs";

const require = createRequire(import.meta.url);
const parser = require(
  path.resolve(
    path.dirname(new URL(import.meta.url).pathname),
    "../../node_modules/.pnpm/@babel+parser@7.29.0/node_modules/@babel/parser",
  ),
);

const args = process.argv.slice(2);
const corpus = args[0];
const out = args[1];
const option = (name, fallback) => {
  const index = args.indexOf(name);
  return index >= 0 ? args[index + 1] : fallback;
};
const perRule = Number(option("--per-rule", 12));
let state = Number(option("--seed", 7));
const random = () => ((state = (state * 1103515245 + 12345) % 2 ** 31) / 2 ** 31);

function walkFiles(dir, acc = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === "node_modules" || entry.name.startsWith(".")) continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) walkFiles(full, acc);
    else if (/\.tsx$/.test(entry.name) && !/\.d\.tsx$/.test(entry.name)) acc.push(full);
  }
  return acc;
}

function parse(source) {
  return parser.parse(source, {
    sourceType: "module",
    plugins: ["typescript", "jsx", "decorators-legacy", "topLevelAwait"],
    errorRecovery: false,
  });
}

const isJsx = (node) => node && (node.type === "JSXElement" || node.type === "JSXFragment");
const unparen = (node) => {
  while (node && (node.type === "ParenthesizedExpression" || node.type === "TSAsExpression"))
    node = node.expression;
  return node;
};

// A component of the module: a function (declaration, or arrow/function expression bound to a
// const) named in PascalCase, with at most one parameter that is a plain identifier, whose
// body returns JSX at its top level (or is a JSX expression). Returns its pieces.
function components(ast) {
  const found = [];
  const consider = (name, fn, exported, statement) => {
    if (!/^[A-Z]/.test(name || "")) return;
    if (fn.params.length > 1) return;
    if (fn.params.length === 1 && fn.params[0].type !== "Identifier") return;
    if (fn.async || fn.generator) return;
    const props = fn.params[0]?.name ?? null;
    if (fn.body.type !== "BlockStatement") {
      const expr = unparen(fn.body);
      if (!isJsx(expr)) return;
      found.push({ name, fn, props, exported, statement, ret: null, jsx: expr, expressionBody: true });
      return;
    }
    const ret = fn.body.body.find(
      (s) => s.type === "ReturnStatement" && isJsx(unparen(s.argument)),
    );
    if (!ret) return;
    found.push({ name, fn, props, exported, statement, ret, jsx: unparen(ret.argument), expressionBody: false });
  };
  for (const top of ast.program.body) {
    let statement = top;
    let exported = false;
    let node = top;
    if (top.type === "ExportNamedDeclaration" || top.type === "ExportDefaultDeclaration") {
      exported = true;
      node = top.declaration;
      if (!node) continue;
    }
    if (node.type === "FunctionDeclaration" && node.id) consider(node.id.name, node, exported, statement);
    if (node.type === "VariableDeclaration") {
      for (const d of node.declarations) {
        const init = unparen(d.init);
        if (
          d.id.type === "Identifier" &&
          init &&
          (init.type === "ArrowFunctionExpression" || init.type === "FunctionExpression")
        )
          consider(d.id.name, init, exported, statement);
      }
    }
  }
  return found;
}

// The module's imported component names (capitalized imported bindings used as a JSX tag), and
// imported bindings that are called somewhere.
function importedInfo(ast, source) {
  const names = new Set();
  for (const s of ast.program.body)
    if (s.type === "ImportDeclaration" && s.importKind !== "type")
      for (const sp of s.specifiers)
        if (sp.importKind !== "type") names.add(sp.local.name);
  const tags = [...names].filter(
    (n) => /^[A-Z]/.test(n) && new RegExp(`<${n}[\\s>/.]`).test(source) && !/^(Show|For|Index|Switch|Match|Suspense|ErrorBoundary|Dynamic|Portal|Loading|Errored|Repeat|Reveal)$/.test(n),
  );
  return { names, tags };
}

// The source edits for one seeded instance. Every position keeps the component's own code and
// adds the bug where the position says.
function seed(source, ast, comp, snippet, position, info) {
  const edits = []; // [start, end, text]
  const ids = { n: 0 };
  const props = comp.props ?? "props";
  const ctx = {
    props,
    hasProps: comp.props !== null,
    importedTag: info.tags[0] ?? null,
    componentName: comp.name,
  };
  if (position.needs?.(ctx, comp) === false) return null;
  const plan = position.plan(ctx, null, snippet);
  if (!plan) return null;
  // Imports at the top (after leading directives).
  let importAt = 0;
  for (const s of ast.program.body) {
    if (s.type === "ExpressionStatement" && s.directive) importAt = s.end;
    else break;
  }
  if (ast.program.directives?.length) importAt = ast.program.directives.at(-1).end;
  const imports = [...new Set([...(snippet.imports ?? []), ...(position.imports ?? [])])];
  const importText = imports.length ? `\n${imports.join("\n")}\n` : "";
  edits.push([importAt, importAt, importText]);

  // plan: { stmt?: string (component top), jsx?: string (child of the returned root),
  //         module?: string (module level, after imports), after?: string (module end) }
  if (plan.stmt != null) {
    if (comp.expressionBody) {
      const b = comp.fn.body;
      // `=> (<jsx/>)` becomes `=> { stmt; return (<jsx/>) }`; parentheses included.
      edits.push([b.start - (source[b.start - 1] === "(" ? 1 : 0), b.start - (source[b.start - 1] === "(" ? 1 : 0), `{\n${plan.stmt}\nreturn `]);
      let end = b.end;
      if (source[end] === ")") end += 1;
      edits.push([end, end, "\n}"]);
    } else {
      const first = comp.fn.body.body[0];
      let at = comp.fn.body.start + 1;
      if (plan.stmtAfterFirstCall) {
        const call = comp.fn.body.body.find(
          (s) => s !== comp.ret && /\b[A-Za-z_$][\w$]*\(/.test(source.slice(s.start, s.end)),
        );
        if (call) at = call.end;
      }
      void first;
      edits.push([at, at, `\n${plan.stmt}\n`]);
    }
  }
  if (plan.jsx != null) {
    const root = comp.jsx;
    if (root.type === "JSXElement" && !root.openingElement.selfClosing) {
      const at = root.openingElement.end;
      edits.push([at, at, plan.jsx]);
    } else {
      edits.push([root.start, root.start, "<>"]);
      edits.push([root.end, root.end, `${plan.jsx}</>`]);
    }
  }
  if (plan.module != null) {
    // After the last import.
    const lastImport = ast.program.body.filter((s) => s.type === "ImportDeclaration").at(-1);
    const at = lastImport ? lastImport.end : importAt;
    edits.push([at, at, `\n${plan.module}\n`]);
  }
  if (plan.after != null) edits.push([source.length, source.length, `\n${plan.after}\n`]);
  // A pure statement at the module's end: the explainer asks F1 whether the module completes.
  edits.push([source.length, source.length, `\nvoid "@recall-end";\n`]);
  void ids;
  edits.sort((a, b) => b[0] - a[0] || 0);
  let text = source;
  for (const [s, e, t] of edits) text = text.slice(0, s) + t + text.slice(e);
  return text;
}

// Minimal hosts: the same seeds in a module that is only the component, rendered (`render`) or
// not, so a silent corpus seed can be told from a position or a bug the rule never reports.
const MINIMAL = {
  "min-rendered": `import { render } from "@solidjs/web";
export function App(props: { title: string; html: string; flag: boolean; items: number[] }) {
  return <div class="app">app</div>;
}
render(() => <App title="t" html="h" flag={true} items={[1]} />, document.getElementById("root")!);
`,
  "min-exported": `export function App(props: { title: string; html: string; flag: boolean; items: number[] }) {
  return <div class="app">app</div>;
}
`,
};

function main() {
  const files = walkFiles(corpus).sort();
  // Candidate hosts: a component per file, files shuffled deterministically.
  const hosts = [];
  for (const file of files) {
    if (/(\.test|\.spec|\.stories|\.story)\.tsx$/.test(file)) continue;
    const source = fs.readFileSync(file, "utf8");
    if (source.length > 40000) continue;
    let ast;
    try {
      ast = parse(source);
    } catch {
      continue;
    }
    const comps = components(ast);
    if (!comps.length) continue;
    hosts.push({ file, source, ast, comps, info: importedInfo(ast, source) });
  }
  for (let i = hosts.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [hosts[i], hosts[j]] = [hosts[j], hosts[i]];
  }
  fs.rmSync(path.join(out, "seeds"), { recursive: true, force: true });
  fs.rmSync(path.join(out, "seeds-nc"), { recursive: true, force: true });
  const manifest = [];
  const write = (rule, posName, n, name, text, meta) => {
    const dir = path.join(out, "seeds", rule.replace("solid/", ""), posName);
    fs.mkdirSync(dir, { recursive: true });
    const file = path.join(dir, `${n}__${name}`);
    fs.writeFileSync(file, text);
    manifest.push({ file: path.relative(out, file), rule, position: posName, variant: "typed", ...meta });
    // The same file where TypeScript does not check it (`// @ts-nocheck`): the rules that stay
    // silent where TypeScript reports the code report here.
    const nc = path.join(out, "seeds-nc", path.relative(path.join(out, "seeds"), file));
    fs.mkdirSync(path.dirname(nc), { recursive: true });
    fs.writeFileSync(nc, `// @ts-nocheck\n${text}`);
    manifest.push({ file: path.relative(out, nc), rule, position: posName, variant: "nocheck", ...meta });
  };
  for (const snippet of SNIPPETS) {
    for (const position of POSITIONS) {
      // Minimal hosts first.
      for (const [hostName, minimal] of Object.entries(MINIMAL)) {
        const ast = parse(minimal);
        const comp = components(ast)[0];
        const text = seed(minimal, ast, comp, snippet, position, importedInfo(ast, minimal));
        if (text) {
          try {
            parse(text);
            write(snippet.rule, position.name, hostName, `${snippet.id}.tsx`, text, {
              snippet: snippet.id, corpus: hostName, component: "App",
            });
          } catch (error) {
            console.error(`minimal ${snippet.id}/${position.name}: ${error.message}`);
          }
        }
      }
      let count = 0;
      // Each (snippet, position) gets its own slice of the shuffled hosts.
      let cursor = Math.floor(random() * hosts.length);
      for (let tries = 0; tries < hosts.length && count < perRule; tries++) {
        const host = hosts[(cursor + tries) % hosts.length];
        const comp = host.comps[Math.floor(random() * host.comps.length)];
        const text = seed(host.source, host.ast, comp, snippet, position, host.info);
        if (!text) continue;
        try {
          parse(text);
        } catch {
          continue;
        }
        count += 1;
        write(snippet.rule, position.name, count, `${snippet.id}__${path.basename(host.file)}`, text, {
          snippet: snippet.id,
          corpus: path.relative(corpus, host.file),
          component: comp.name,
          exported: comp.exported,
        });
      }
    }
  }
  // The unseeded originals, each once (and its @ts-nocheck twin): the score counts a seed as
  // reported only where the rule reports more in the seeded file than in its original.
  for (const dir of ["seeds/_orig", "seeds-nc/_orig"]) fs.mkdirSync(path.join(out, dir), { recursive: true });
  const origs = new Map([...Object.entries(MINIMAL)].map(([k, v]) => [k, v]));
  for (const h of hosts) origs.set(path.relative(corpus, h.file), h.source);
  const used = new Set(manifest.map((e) => e.corpus));
  for (const [key, text] of origs) {
    if (!used.has(key)) continue;
    const name = key.replaceAll("/", "__").replace(/\.tsx$/, "") + ".tsx";
    fs.writeFileSync(path.join(out, "seeds/_orig", name), text);
    fs.writeFileSync(path.join(out, "seeds-nc/_orig", name), `// @ts-nocheck\n${text}`);
  }
  fs.writeFileSync(path.join(out, "manifest.json"), JSON.stringify(manifest, null, 1));
  console.log(`${hosts.length} host files, ${manifest.length} seeded files`);
}

main();
