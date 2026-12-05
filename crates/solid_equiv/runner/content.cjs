"use strict";
// The content oracle's runtime side (`solid_html::content::same_tree`, tests/content_oracle.rs):
// each row `{ ns, tag, a, b }` places `a` and `b` as the `innerHTML` of a fresh element `tag` of
// namespace `ns` (the fragment parser, in that context) and answers whether the two trees are
// the same: node types, namespaces, local names, attributes in order (namespace, name, value),
// text and comment data, children, and a `<template>`'s content (which `isEqualNode` skips).
//
// The fragment parser takes the context element's document's mode (quirks or not) and its
// scripting flag (a `<noscript>`'s content is raw text with it on), so each row is answered in
// four documents: the page's own (no quirks; scripting on in a browser, off in jsdom), the inert
// document of a `<template>`'s content (where Solid's fresh clones live: no scripting), and a
// `DOMParser`'s quirks and limited-quirks documents. The answer is a list of four booleans.
//
// `judge` is written once for both hosts: jsdom here (`node content.cjs rows.json`, the answers
// as JSON on stdout), and a Chromium page that inlines this file (the test's `PAGE`).

const NAMESPACES = {
  html: "http://www.w3.org/1999/xhtml",
  svg: "http://www.w3.org/2000/svg",
  math: "http://www.w3.org/1998/Math/MathML",
};

function sameTree(x, y) {
  const stack = [[x, y]];
  while (stack.length) {
    const [a, b] = stack.pop();
    if (a.nodeType !== b.nodeType) return false;
    if (a.nodeType === 1) {
      if (a.namespaceURI !== b.namespaceURI || a.localName !== b.localName) return false;
      if (a.attributes.length !== b.attributes.length) return false;
      for (let i = 0; i < a.attributes.length; i++) {
        const p = a.attributes[i];
        const q = b.attributes[i];
        if (p.namespaceURI !== q.namespaceURI || p.localName !== q.localName || p.value !== q.value) {
          return false;
        }
      }
      if (a.localName === "template" && a.namespaceURI === NAMESPACES.html) {
        stack.push([a.content, b.content]);
      }
    } else if (a.nodeType === 3 || a.nodeType === 8) {
      if (a.data !== b.data) return false;
    }
    if (a.childNodes.length !== b.childNodes.length) return false;
    for (let i = 0; i < a.childNodes.length; i++) stack.push([a.childNodes[i], b.childNodes[i]]);
  }
  return true;
}

function documents(document) {
  const parser = new document.defaultView.DOMParser();
  const quirks = parser.parseFromString("", "text/html");
  const limited = parser.parseFromString(
    '<!DOCTYPE html PUBLIC "-//W3C//DTD HTML 4.01 Transitional//EN" "http://www.w3.org/TR/html4/loose.dtd">',
    "text/html",
  );
  if (quirks.compatMode !== "BackCompat") throw new Error("no quirks document");
  return [document, document.createElement("template").content.ownerDocument, quirks, limited];
}

function judge(document, rows) {
  const all = documents(document);
  return rows.map(({ ns, tag, a, b }) => {
    try {
      return all.map((owner) => {
        const x = owner.createElementNS(NAMESPACES[ns], tag);
        const y = owner.createElementNS(NAMESPACES[ns], tag);
        x.innerHTML = a;
        y.innerHTML = b;
        return sameTree(x, y);
      });
    } catch (error) {
      return String(error);
    }
  });
}

if (typeof module !== "undefined" && typeof require !== "undefined" && require.main === module) {
  const fs = require("fs");
  const { requireFromCompiler } = require("./paths.cjs");
  const { JSDOM } = requireFromCompiler("jsdom");
  const rows = JSON.parse(fs.readFileSync(process.argv[2], "utf8"));
  const { document } = new JSDOM("<!doctype html><body></body>").window;
  process.stdout.write(JSON.stringify(judge(document, rows)));
}
