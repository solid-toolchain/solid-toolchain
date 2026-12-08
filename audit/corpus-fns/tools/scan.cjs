// Candidate scanner: syntactic shapes per rule over the corpus. Prints TSV: rule\tfile\tline\tcol\tnote
const fs = require('fs');
const path = require('path');
const parser = require(process.env.BABEL_PARSER);
const root = process.argv[2];

const SKIP = (n) => n.startsWith('.') || ['node_modules', 'dist', 'build', 'coverage'].includes(n) || (n.startsWith('__') && n.endsWith('_fixtures__'));
function walkDir(d, out) {
  for (const e of fs.readdirSync(d, { withFileTypes: true })) {
    if (e.isDirectory()) { if (!SKIP(e.name)) walkDir(path.join(d, e.name), out); }
    else if (/\.(tsx|jsx|ts|js|mts|mjs|cts|cjs)$/.test(e.name) && !/\.d\.[mc]?ts$/.test(e.name)) out.push(path.join(d, e.name));
  }
}
const files = [];
for (const c of fs.readdirSync(root)) {
  const p = path.join(root, c);
  if (fs.existsSync(path.join(p, '.corpus-complete'))) walkDir(p, files);
}
const rows = [];
const emit = (rule, file, node, note) => rows.push([rule, path.relative(root, file), node.loc.start.line, node.loc.start.column + 1, (note || '').replace(/\s+/g, ' ').slice(0, 160)].join('\t'));

function walk(node, parent, fn, anc) {
  if (!node || typeof node.type !== 'string') return;
  fn(node, parent, anc);
  anc.push(node);
  for (const k of Object.keys(node)) {
    if (k === 'loc' || k === 'start' || k === 'end' || k === 'extra' || k === 'leadingComments' || k === 'trailingComments' || k === 'innerComments') continue;
    const v = node[k];
    if (Array.isArray(v)) for (const c of v) walk(c, node, fn, anc);
    else if (v && typeof v.type === 'string') walk(v, node, fn, anc);
  }
  anc.pop();
}
const isFn = (n) => n && /^(ArrowFunctionExpression|FunctionExpression|FunctionDeclaration)$/.test(n.type);
const hasJsx = (n) => { let f = false; walk(n, null, (x) => { if (x.type === 'JSXElement' || x.type === 'JSXFragment') f = true; }, []); return f; };
const attrName = (a) => a.name.type === 'JSXNamespacedName' ? a.name.namespace.name + ':' + a.name.name.name : a.name.name;
const tagName = (el) => { const n = el.openingElement.name; return n.type === 'JSXIdentifier' ? n.name : n.type === 'JSXNamespacedName' ? n.namespace.name + ':' + n.name.name : null; };
const isNative = (el) => { const t = tagName(el); return t && /^[a-z]/.test(t) && !t.includes('.'); };
const unwrap = (e) => { while (e && /^(TSAsExpression|TSNonNullExpression|TSSatisfiesExpression|ParenthesizedExpression|TSTypeAssertion)$/.test(e.type)) e = e.expression; return e; };
function fnName(n, parent) {
  if (n.id) return n.id.name;
  if (parent && parent.type === 'VariableDeclarator' && parent.id.type === 'Identifier') return parent.id.name;
  return null;
}
const isComponentish = (n, parent) => { const nm = fnName(n, parent); return nm && /^[A-Z]/.test(nm) && hasJsx(n.body); };

for (const file of files) {
  let src;
  try { src = fs.readFileSync(file, 'utf8'); } catch { continue; }
  const ts = /\.[mc]?tsx?$/.test(file);
  let ast;
  try {
    ast = parser.parse(src, { sourceType: 'module', errorRecovery: true, plugins: [ts ? ['typescript', {}] : 'flow', 'jsx', 'decorators-legacy', 'importAttributes'].filter(Boolean) });
  } catch (e) {
    try { ast = parser.parse(src, { sourceType: 'module', errorRecovery: true, plugins: ['typescript', 'jsx', 'decorators-legacy'] }); } catch { continue; }
  }
  const solidImports = new Map(); // local -> imported
  for (const s of ast.program.body) {
    if (s.type === 'ImportDeclaration' && /^(solid-js|@solidjs\/web|solid-js\/web|solid-js\/store|@solidjs\/signals)$/.test(s.source.value)) {
      for (const sp of s.specifiers) if (sp.type === 'ImportSpecifier') solidImports.set(sp.local.name, sp.imported.name || sp.imported.value);
    }
  }
  walk(ast.program, null, (n, parent, anc) => {
    // prefer-for: .map in JSX child container
    if (n.type === 'JSXExpressionContainer' && parent && (parent.type === 'JSXElement' || parent.type === 'JSXFragment')) {
      walk(n.expression, null, (m) => {
        if (m.type === 'CallExpression' && m.callee.type === 'MemberExpression' && !m.callee.computed && m.callee.property.name === 'map' && m.arguments[0] && isFn(m.arguments[0]) && hasJsx(m.arguments[0])) emit('prefer-for', file, m, src.slice(m.start, Math.min(m.end, m.start + 100)));
      }, []);
    }
    if (n.type === 'JSXElement') {
      const nat = isNative(n);
      const t = tagName(n);
      // self-closing-comp
      if (n.closingElement && n.children.every((c) => c.type === 'JSXText' && /^\s*$/.test(c.value) && (c.value === '' || c.value.includes('\n')))) emit('self-closing-comp', file, n, t);
      for (const a of n.openingElement.attributes) {
        if (a.type !== 'JSXAttribute') continue;
        const nm = attrName(a);
        const v = a.value;
        const ve = v && v.type === 'JSXExpressionContainer' ? unwrap(v.expression) : v;
        if (nat) {
          if (nm === 'innerHTML' || nm === 'prop:innerHTML' || nm === 'textContent' && false) emit('no-innerhtml', file, a, src.slice(a.start, Math.min(a.end, a.start + 100)));
          if (['className', 'htmlFor', 'key'].includes(nm)) emit('no-react-specific-props', file, a, t + ' ' + nm);
          if (nm === 'style') emit('style-prop', file, a, t + ' ' + (ve ? ve.type : 'bare') + ' ' + src.slice(a.start, Math.min(a.end, a.start + 120)));
          if (/^on[a-z]/.test(nm) || /^on(DoubleClick|Change)$/.test(nm) || (/^on:/.test(nm))) emit('event-handlers', file, a, t + ' ' + nm);
          if (['draggable', 'autocorrect', 'spellcheck', 'contenteditable', 'contentEditable', 'translate', 'hidden', 'autocapitalize', 'writingsuggestions'].includes(nm) || /^aria-/.test(nm)) {
            if (!v || (ve && (ve.type === 'BooleanLiteral' || ve.type === 'ConditionalExpression' || ve.type === 'LogicalExpression' || ve.type === 'Identifier' || ve.type === 'CallExpression' || ve.type === 'MemberExpression'))) emit('no-boolean-enumerated-attribute', file, a, t + ' ' + src.slice(a.start, Math.min(a.end, a.start + 100)));
          }
          if (nm === 'class' && ve && (ve.type === 'TemplateLiteral' || ve.type === 'BinaryExpression' || (ve.type === 'CallExpression' && ve.callee.type === 'MemberExpression' && ve.callee.property.name === 'join'))) emit('prefer-structured-class', file, a, src.slice(a.start, Math.min(a.end, a.start + 100)));
          if (['href', 'src', 'action', 'formaction', 'formAction', 'xlink:href', 'data'].includes(nm)) emit('url-attr', file, a, t + ' ' + src.slice(a.start, Math.min(a.end, a.start + 100)));
        }
        if (nm === 'keyed' || nm === 'fallback' && false) emit('no-restated-default-options', file, a, t + ' ' + src.slice(a.start, Math.min(a.end, a.start + 60)));
      }
    }
    // jsx-no-script-url
    if ((n.type === 'StringLiteral' && /javascript\s*:/i.test(n.value)) || (n.type === 'TemplateElement' && /javascript\s*:/i.test(n.value.cooked || ''))) emit('jsx-no-script-url', file, n, n.value.cooked || n.value);
    // components
    if (isFn(n) && isComponentish(n, parent)) {
      const p0 = n.params[0];
      if (p0 && (p0.type === 'ObjectPattern' || (p0.type === 'AssignmentPattern' && p0.left.type === 'ObjectPattern'))) emit('no-destructure', file, p0, fnName(n, parent) + ' param');
      if (p0 && p0.type === 'Identifier' && n.body.type === 'BlockStatement') {
        for (const s of n.body.body) if (s.type === 'VariableDeclaration') for (const d of s.declarations) if (d.id.type === 'ObjectPattern' && d.init && unwrap(d.init).type === 'Identifier' && unwrap(d.init).name === p0.name) emit('no-destructure', file, d.id, fnName(n, parent) + ' body');
        // components-return-once: early returns / final conditional
        if (n.body.type === 'BlockStatement') {
          const body = n.body.body;
          let early = false;
          for (let i = 0; i < body.length; i++) {
            const s = body[i];
            if (i < body.length - 1 || s.type !== 'ReturnStatement') {
              walk(s, null, (x, _p, a2) => { if (x.type === 'ReturnStatement' && !a2.some(isFn)) { if (!early) emit('components-return-once', file, x, fnName(n, parent) + ' early'); early = true; } }, []);
            } else if (s.argument && /^(ConditionalExpression|LogicalExpression)$/.test(unwrap(s.argument).type)) emit('components-return-once', file, s, fnName(n, parent) + ' final ' + unwrap(s.argument).type);
          }
        }
        // reactivity: const x = props.y top-level
        for (const s of n.body.body) if (s.type === 'VariableDeclaration') for (const d of s.declarations) {
          if (!d.init) continue;
          let usesProps = false;
          walk(d.init, null, (x, _p, a2) => { if (x.type === 'MemberExpression' && x.object.type === 'Identifier' && x.object.name === p0.name && !a2.some(isFn)) usesProps = true; }, []);
          if (usesProps) emit('reactivity', file, d, fnName(n, parent) + ' ' + src.slice(d.start, Math.min(d.end, d.start + 100)));
        }
      }
      if (n.body.type !== 'BlockStatement' && /^(ConditionalExpression|LogicalExpression)$/.test(unwrap(n.body).type)) emit('components-return-once', file, n.body, fnName(n, parent) + ' arrow-final');
    }
    // calls
    if (n.type === 'CallExpression' && n.callee.type === 'Identifier') {
      const imp = solidImports.get(n.callee.name);
      if (imp) {
        if ((imp === 'createEffect' || imp === 'createRenderEffect' || imp === 'createComputed') && n.arguments.length === 1) emit('no-single-arg-create-effect', file, n, imp);
        if (imp === 'createSignal' && parent.type === 'VariableDeclarator' && parent.id.type === 'ArrayPattern') emit('signal-tuple', file, parent, src.slice(parent.start, Math.min(parent.end, parent.start + 100)));
        if (/^create(Signal|Store|Memo|Effect|Resource|Root|Projection|Optimistic|OptimisticStore)$/.test(imp) && !anc.some(isFn)) emit('no-module-scope-reactive-primitive', file, n, imp);
        if (n.arguments.some((a) => a.type === 'ObjectExpression' && a.properties.some((p) => p.key && /^(ownedWrite|lazy|sync|transparent|defer|schedule|keyed)$/.test(p.key.name || p.key.value)))) emit('no-restated-default-options', file, n, imp + ' ' + src.slice(n.start, Math.min(n.end, n.start + 100)));
        if (imp === 'createMemo' && n.arguments[0] && isFn(n.arguments[0])) {
          walk(n.arguments[0], null, (x) => { if (x.type === 'CallExpression' && x.callee.type === 'Identifier' && /^set[A-Z]/.test(x.callee.name)) emit('no-write-in-pure-computation', file, x, 'memo ' + x.callee.name); }, []);
        }
      }
    }
    // let without init
    if (n.type === 'VariableDeclaration' && (n.kind === 'let' || n.kind === 'var')) for (const d of n.declarations) if (!d.init && d.id.type === 'Identifier') emit('no-unassigned-vars', file, d, n.kind + ' ' + d.id.name);
    // use server
    if ((n.type === 'Directive' && n.value.value === 'use server')) emit('use-server', file, n, '');
  }, []);
  // imports of 1.x names
  for (const s of ast.program.body) if (s.type === 'ImportDeclaration' && /^(solid-js|solid-js\/web|solid-js\/store|@solidjs\/web)$/.test(s.source.value)) for (const sp of s.specifiers) if (sp.type === 'ImportSpecifier') emit('solid-import', file, sp, s.source.value + ' ' + (sp.imported.name || sp.imported.value));
}
process.stdout.write(rows.join('\n') + '\n');
