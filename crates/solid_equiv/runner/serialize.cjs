"use strict";
// What the harness compares of a DOM tree: what a user (or code reading the DOM) can observe,
// not the runtime's bookkeeping.
//
// - Elements with their attributes sorted by name (attribute order is not observable through
//   selectors, styles or accessibility; two compilers may set static and dynamic ones in another
//   order), and the live properties an attribute does not reflect: `value`/`checked` of form
//   controls, `selected` of options, and own expando properties (`prop:` bindings), except the
//   runtime's (`$$…`, `_$…`); in a fix check also `STATEFUL`'s built-in ones.
// - Text, with adjacent text nodes merged and empty ones dropped.
// - No comments: they are hydration and insertion markers (`<!--$-->`, `<!---->`), which differ
//   between compilers that place holes differently (batch 2 step 8) with no visible effect.
// - No hydration keys (`_hk`, `data-hk`): the runtime leaves them on hydrated elements; whether
//   hydration reused the server's elements is checked on its own (`hydration` entries).
//
// SSR HTML is compared twice (run.cjs): as bytes (`html-bytes`) and as the tree it parses to
// (`html`: `serializeHtml`, attributes sorted, comments and keys kept, since the client hydrates
// against them).

const { describeValue } = require("./stubs.cjs");

// `renames` (a fix check, run.cjs): attribute names, lower-cased, that read as another name
// (`null`: left out), as the fix declares it renames them, on the elements its edits rename,
// for the props their edits rename: `MARKER` names them (`data-equiv-fix="className key"`), and
// is itself left out. Every other attribute is compared as it is.
const MARKER = "data-equiv-fix";

// A fix check's reading of a `style` attribute on the elements a key rename marks
// (`FixRename::style_renames`, src/lib.rs: `[from, to]`, `fontSize` to `font-size`). A style
// string's object form declares no reading: its `style` is compared as written, everywhere.
//
// The rename's contract: the fixed side's declaration block is the original's with the
// destination's declaration added, and nothing else. So the two sides are read apart
// (`original`: side A), from the element's own CSSOM (`element.style`: every entry's name,
// value and priority, in order; no scratch copy, so what the run's CSS parser made of each side's
// own text is what is compared):
//
// - the original's block, whole. If it already holds an entry the destination would write (the
//   destination itself, or what the parser expands or aliases it to: `written`), the rename
//   replaces a declaration that works: the reading says so (`!already writes`), which the fixed
//   side never matches;
// - the fixed side's block without the entries the destination writes.
//
// `written(document, to)`: the names the declaration `to: …` leaves in a block, asked of the
// run's own CSS engine with a value every property takes (`inherit`), so a shorthand's longhands and
// an alias's target are the engine's, not a table's. An engine that does not know `to` leaves
// only `to` itself.
//
// An empty block reads as no attribute (the destination may be all the fixed side has, and the
// original's dead `fontSize:10px` text is an attribute with an empty block). An element with no
// CSSOM (MathML in jsdom) is read as the HTML bytes are.
//
// `renameStyleText(text, reading)` (the server's HTML bytes, and an element with no CSSOM): on
// the original, the first declaration whose name is exactly `from` gets the name `to`; the fixed
// side's text is as written. So the bytes must be equal but for that one name: a changed value,
// another declaration, a `;` more or less all show.
const writtenNames = new WeakMap();
// The scratch blocks `written` asks: no write of the run (run.cjs, `hookStyles`).
const scratchStyles = new WeakSet();
function written(document, to) {
  let byName = writtenNames.get(document);
  if (!byName) writtenNames.set(document, (byName = new Map()));
  let names = byName.get(to);
  if (!names) {
    names = new Set([to]);
    const scratch = document.createElement("div");
    try {
      scratchStyles.add(scratch.style);
      scratch.style.cssText = `${to}:inherit`;
      for (let i = 0; i < scratch.style.length; i++) names.add(scratch.style[i]);
    } catch {
      // No CSSOM here: the name itself.
    }
    byName.set(to, names);
  }
  return names;
}

function renameStyleText(text, reading) {
  if (!reading.original) return text;
  const parts = text.split(";");
  for (const [from, to] of reading.renames) {
    const at = parts.findIndex(part => part.startsWith(from + ":"));
    if (at >= 0) parts[at] = to + parts[at].slice(from.length);
  }
  return parts.join(";");
}

// `null`: no attribute.
function readStyleBlock(element, text, reading) {
  const style = element.style;
  if (!style || typeof style.getPropertyValue !== "function") {
    const read = renameStyleText(text, reading);
    return read === "" ? null : read;
  }
  const names = new Set();
  for (const [, to] of reading.renames) for (const name of written(element.ownerDocument, to)) names.add(name);
  const entries = [];
  const taken = [];
  for (let i = 0; i < style.length; i++) {
    const name = style[i];
    if (names.has(name)) {
      if (reading.original) taken.push(name);
      continue;
    }
    const priority = style.getPropertyPriority(name);
    entries.push(`${name}:${style.getPropertyValue(name)}${priority ? ` !${priority}` : ""}`);
  }
  if (taken.length > 0) return `!already writes ${taken.join(",")}: ${text}`;
  return entries.length === 0 ? null : entries.join(";");
}

// What a rename map holds for an attribute read as a style block (run.cjs):
// `{ renames, original }`; on an element, the renames its mark names (`style:fontsize`, the key
// lower-cased as the mark's names are: `scoped`), so a key renamed on one element is not on
// another that also has it.
const styleReading = (renamed, scoped) =>
  renamed !== null && typeof renamed === "object"
    ? { original: renamed.original, renames: renamed.renames.filter(([from]) => scoped.has(`style:${from.toLowerCase()}`)) }
    : null;

// The names (lower-cased) `MARKER`'s value lists, or `null` for an unmarked element.
function markerNames(value) {
  return value == null ? null : new Set(value.toLowerCase().split(" ").filter(Boolean));
}

// A fix check's stateful properties (fable-pr50 X2): built-in properties that live on the
// prototype (so `Object.keys` misses them), that a `prop:` binding or a ref can set and no
// attribute reflects. Serialized when they differ from a fresh element of the same tag.
const STATEFUL = [
  "indeterminate",
  "volume",
  "muted",
  "currentTime",
  "playbackRate",
  "scrollTop",
  "scrollLeft",
  "open",
  "disabled",
  "srcObject"
];

// A fresh element per document, namespace and tag: the defaults `STATEFUL` compares with.
const freshElements = new WeakMap();
function freshOf(element) {
  const document = element.ownerDocument;
  let byTag = freshElements.get(document);
  if (!byTag) freshElements.set(document, (byTag = new Map()));
  const key = `${element.namespaceURI} ${element.localName}`;
  let fresh = byTag.get(key);
  if (!fresh) byTag.set(key, (fresh = document.createElementNS(element.namespaceURI, element.localName)));
  return fresh;
}

function statefulProps(element, props) {
  let fresh = null;
  for (const key of STATEFUL) {
    if (!(key in element)) continue;
    let value;
    let initial;
    try {
      value = element[key];
      fresh ??= freshOf(element);
      initial = fresh[key];
    } catch (error) {
      props.push(`.${key}=<throws ${error && error.message}>`);
      continue;
    }
    if (!Object.is(value, initial)) props.push(`.${key}=${describeValue(value)}`);
  }
}

function serializeChildren(node, out, html = false, renames = null, stateful = false) {
  let text = null;
  const flush = () => {
    if (text !== null && text !== "") out.push(JSON.stringify(normalizeMessage(text)));
    text = null;
  };
  for (let child = node.firstChild; child; child = child.nextSibling) {
    if (child.nodeType === 3) {
      text = (text ?? "") + child.data;
      continue;
    }
    if (child.nodeType === 8) {
      if (html) {
        flush();
        out.push(`<!--${child.data}-->`);
      }
      continue;
    }
    flush();
    if (child.nodeType === 1) serializeElement(child, out, html, renames, stateful);
    else if (child.nodeType === 11) serializeChildren(child, out, html, renames, stateful);
  }
  flush();
}

function serializeElement(element, out, html = false, renames = null, stateful = false) {
  const tag = element.nodeName.toLowerCase();
  const attributes = [];
  const scoped = renames !== null ? markerNames(element.getAttribute(MARKER)) : null;
  for (const attribute of element.attributes) {
    if (!html && (attribute.name === "_hk" || attribute.name === "data-hk")) continue;
    let name = attribute.name;
    if (renames !== null && name === MARKER) continue;
    let value = attribute.value;
    if (scoped && scoped.has(name.toLowerCase())) {
      const renamed = renames.get(name.toLowerCase());
      if (renamed === null) continue;
      const reading = styleReading(renamed, scoped);
      if (reading) {
        value = readStyleBlock(element, value, reading);
        // An empty block: as absent (see `readStyleBlock`).
        if (value === null) continue;
      } else if (renamed !== undefined) name = renamed;
    }
    attributes.push(`${name}=${JSON.stringify(normalizeMessage(value))}`);
  }
  attributes.sort();
  const props = [];
  if (tag === "input" || tag === "textarea" || tag === "select") {
    props.push(`.value=${JSON.stringify(element.value)}`);
    if (tag === "input") props.push(`.checked=${element.checked}`);
  }
  if (tag === "option") props.push(`.selected=${element.selected}`);
  if (stateful) statefulProps(element, props);
  for (const key of Object.keys(element)) {
    if (key.startsWith("$$") || key.startsWith("_$")) continue;
    let value;
    try {
      value = describeValue(element[key]);
    } catch (error) {
      value = `<throws ${error && error.message}>`;
    }
    props.push(`.${key}=${value}`);
  }
  out.push(`<${[tag, ...attributes, ...props].join(" ")}>`);
  if (tag === "template" && element.content) serializeChildren(element.content, out, html, renames, stateful);
  serializeChildren(element, out, html, renames, stateful);
  out.push(`</${tag}>`);
}

// SSR HTML as the tree a browser parses it to (in a `<template>`, so no element is moved into
// a `<head>` or `<body>`).
function serializeHtml(html, document, renames = null) {
  const template = document.createElement("template");
  template.innerHTML = html;
  const out = [];
  serializeChildren(template.content, out, true, renames);
  return out.join("");
}

// `stateful`: a fix check's, with `STATEFUL`'s properties.
function serializeDom(node, renames = null, stateful = false) {
  const out = [];
  serializeChildren(node, out, false, renames, stateful);
  return out.join("");
}

// `nodes` (a fix check's: what a run added outside its container), as `serializeDom` does.
function serializeNodes(nodes, renames = null) {
  const out = [];
  for (const node of nodes) {
    if (node.nodeType === 1) serializeElement(node, out, false, renames, true);
    else if (node.nodeType === 3 && node.data !== "") out.push(JSON.stringify(normalizeMessage(node.data)));
  }
  return out.join("");
}

// SSR HTML's bytes with `renames` applied to the attributes of the tags carrying `MARKER` (left
// out itself): one pass over the text, no parse (a tag's attribute values are quoted, and `>`/`<`
// in text are escaped).
function renameHtmlAttributes(html, renames) {
  if (!renames || renames.size === 0) return html;
  let out = "";
  let at = 0;
  const length = html.length;
  const nameChar = c => c !== undefined && !/[\s"'>\/=]/.test(c);
  while (at < length) {
    const open = html.indexOf("<", at);
    if (open < 0 || !/[A-Za-z]/.test(html[open + 1] ?? "")) {
      const stop = open < 0 ? length : open + 1;
      out += html.slice(at, stop);
      at = stop;
      continue;
    }
    // The tag name.
    let i = open + 1;
    while (i < length && nameChar(html[i])) i++;
    out += html.slice(at, i);
    // Its attributes, up to the `>` outside quotes: each as (text before its name, its name,
    // the rest), then written once whether the tag is marked is known.
    const parts = [];
    let scoped = null;
    while (i < length && html[i] !== ">") {
      const start = i;
      while (i < length && /\s/.test(html[i])) i++;
      const nameStart = i;
      while (i < length && nameChar(html[i])) i++;
      const name = html.slice(nameStart, i);
      let end = i;
      if (html[end] === "=") {
        end++;
        const quote = html[end];
        if (quote === '"' || quote === "'") {
          const close = html.indexOf(quote, end + 1);
          end = close < 0 ? length : close + 1;
        } else {
          while (end < length && !/[\s>]/.test(html[end])) end++;
        }
      }
      if (end === start) {
        // A stray `/` or quote: copied as is.
        parts.push([html[i], "", ""]);
        i++;
        continue;
      }
      if (name.toLowerCase() === MARKER) {
        const value = html.slice(i, end).replace(/^=/, "").replace(/^["']|["']$/g, "");
        scoped = markerNames(value);
      }
      parts.push([html.slice(start, nameStart), name, html.slice(i, end)]);
      i = end;
    }
    for (const [before, name, rest] of parts) {
      if (name.toLowerCase() === MARKER) continue;
      const renamed = scoped && name && scoped.has(name.toLowerCase()) ? renames.get(name.toLowerCase()) : undefined;
      const reading = renamed === undefined ? null : styleReading(renamed, scoped);
      if (renamed === null) {
        // Left out, with the whitespace before it.
      } else if (reading) {
        // `="…"`: the original's renamed declaration under its new name, the rest as written.
        const quoted = /^=(["'])([\s\S]*)\1$/.exec(rest);
        if (quoted) out += before + name + `=${quoted[1]}${renameStyleText(quoted[2], reading)}${quoted[1]}`;
        else out += before + name + rest;
      } else if (renamed !== undefined) {
        out += before + renamed + rest;
      } else {
        out += before + name + rest;
      }
    }
    at = i;
  }
  return out;
}

// A value an `expect()` received, deeply but boundedly, without stubs' reactivity.
function serializeValue(value, depth = 0, seen = new Set()) {
  if (value === null || value === undefined) return String(value);
  const type = typeof value;
  if (type === "string") return JSON.stringify(value);
  if (type === "number" || type === "boolean" || type === "bigint") return String(value);
  if (type === "symbol") return value.toString();
  try {
    if (value.__equivStub) return `stub:${value.__equivPath}`;
  } catch {}
  if (type === "function") return `fn:${value.name || "anonymous"}`;
  if (typeof value.nodeType === "number") {
    if (value.nodeType === 3) return `#text${JSON.stringify(value.data)}`;
    if (value.nodeType === 1 || value.nodeType === 11) {
      const out = [];
      if (value.nodeType === 1) serializeElement(value, out);
      else serializeChildren(value, out);
      return out.join("");
    }
    return `#node${value.nodeType}`;
  }
  if (value instanceof Error) return `Error(${JSON.stringify(normalizeMessage(String(value.message)))})`;
  if (depth > 3 || seen.has(value)) return "…";
  seen.add(value);
  try {
    if (Array.isArray(value)) return `[${value.map(v => serializeValue(v, depth + 1, seen)).join(",")}]`;
    if (value instanceof Map) {
      return `Map{${[...value].map(([k, v]) => `${serializeValue(k, depth + 1, seen)}=>${serializeValue(v, depth + 1, seen)}`).join(",")}}`;
    }
    if (value instanceof Set) return `Set{${[...value].map(v => serializeValue(v, depth + 1, seen)).join(",")}}`;
    if (typeof value.then === "function") return "Promise";
    const keys = Object.keys(value).slice(0, 24);
    return `{${keys.map(k => `${k}:${serializeValue(value[k], depth + 1, seen)}`).join(",")}}`;
  } catch (error) {
    return `<throws ${error && error.message}>`;
  } finally {
    seen.delete(value);
  }
}

// Compiled source text reaches observations: error messages (`_el$3 is not defined`) and
// functions stringified into the DOM or HTML (an attribute given a function). The names a
// compiler generates (`_tmpl$4`, `_v$6`) and the ones the CommonJS conversion gives imports
// (`import_web5`, numbered by import order) are not behaviour, so they read as `_$gen` and
// `import_$`.
function normalizeMessage(message) {
  return message
    .replace(/(?<![A-Za-z0-9_$])_[A-Za-z]*\$[A-Za-z0-9$]*(?![A-Za-z0-9_$])/g, "_$gen")
    .replace(/(?<![A-Za-z0-9_$])import_[A-Za-z0-9_$]+/g, "import_$");
}

module.exports = {
  readStyleBlock,
  scratchStyles,
  renameStyleText,
  MARKER,
  markerNames,
  serializeHtml,
  serializeDom,
  serializeNodes,
  serializeValue,
  normalizeMessage,
  renameHtmlAttributes
};
