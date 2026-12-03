"use strict";
// Two runs' logs, compared per category (run.cjs names them): each category's entries must be
// equal as a sequence. One difference per differing category: the first entry where they part.

//
// `callsAsSet` (a fix check): the `calls` category compares the calls as a multiset, in no
// order, a call with no arguments (a stub getter's read) once however often it ran: a fix that
// moves a read into a tracked scope changes how often a getter runs, which is not behaviour (a
// pure read), but a new call, one more call with arguments (a handler run twice), or one with
// another `this` or arguments, is. Linear in the entries (counted in maps, not sorted).
function compare(a, b, { callsAsSet = false } = {}) {
  const byCategory = entries => {
    const map = new Map();
    for (const entry of entries) {
      const space = entry.indexOf(" ");
      const category = space < 0 ? entry : entry.slice(0, space);
      if (!map.has(category)) map.set(category, []);
      map.get(category).push(entry.slice(space + 1));
    }
    return map;
  };
  const left = byCategory(a);
  const right = byCategory(b);
  const categories = [...new Set([...left.keys(), ...right.keys()])].sort();
  const differences = [];
  for (const category of categories) {
    const x = left.get(category) ?? [];
    const y = right.get(category) ?? [];
    if (callsAsSet && category === "calls") {
      const difference = multisetDifference(x, y);
      if (difference) differences.push({ category, ...difference });
      continue;
    }
    const length = Math.max(x.length, y.length);
    for (let index = 0; index < length; index++) {
      if (x[index] !== y[index]) {
        differences.push({
          category,
          index,
          a: clip(x[index] ?? "(end)"),
          b: clip(y[index] ?? "(end)"),
          // Context: the entry before, in both.
          before: index > 0 ? clip(x[index - 1]) : null
        });
        break;
      }
    }
  }
  return differences;
}

// A call with no arguments: `call <path>() this=<this>` (the path itself may end in `()`).
function isRead(entry) {
  if (!entry.startsWith("call ")) return false;
  const at = entry.lastIndexOf(") this=");
  return at > 0 && entry[at - 1] === "(";
}

// Each side's calls counted (a read counted once). A difference names the first call side A
// makes more often than side B, and the first side B makes more often than side A (`(none)`
// where there is none), each in its side's order. `index` is the first one's position.
function multisetDifference(x, y) {
  const counts = entries => {
    const map = new Map();
    for (const entry of entries) map.set(entry, isRead(entry) ? 1 : (map.get(entry) ?? 0) + 1);
    return map;
  };
  const left = counts(x);
  const right = counts(y);
  const excess = (entries, side, other) => {
    for (let index = 0; index < entries.length; index++) {
      const here = side.get(entries[index]);
      const there = other.get(entries[index]) ?? 0;
      if (here > there) return { index, entry: here - there > 1 ? `${entries[index]} ×${here - there}` : entries[index] };
    }
    return null;
  };
  const a = excess(x, left, right);
  const b = excess(y, right, left);
  if (!a && !b) return null;
  return { index: (a ?? b).index, a: clip(a?.entry ?? "(none)"), b: clip(b?.entry ?? "(none)"), before: null };
}

function clip(text) {
  return text.length > 600 ? text.slice(0, 600) + "…" : text;
}

module.exports = { compare };
