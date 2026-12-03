"use strict";
// Two runs' logs, compared per category (run.cjs names them): each category's entries must be
// equal as a sequence. One difference per differing category: the first entry where they part.

//
// `callsAsSet` (a fix check): the `calls` category compares the distinct calls, sorted: a fix
// that moves a read into a tracked scope changes how often a stub getter runs, which is not
// behaviour (a pure read), but a new call, or one with another `this` or arguments, is.
function compare(a, b, { callsAsSet = false } = {}) {
  const byCategory = entries => {
    const map = new Map();
    for (const entry of entries) {
      const space = entry.indexOf(" ");
      const category = space < 0 ? entry : entry.slice(0, space);
      if (!map.has(category)) map.set(category, []);
      map.get(category).push(entry.slice(space + 1));
    }
    if (callsAsSet && map.has("calls")) map.set("calls", [...new Set(map.get("calls"))].sort());
    return map;
  };
  const left = byCategory(a);
  const right = byCategory(b);
  const categories = [...new Set([...left.keys(), ...right.keys()])].sort();
  const differences = [];
  for (const category of categories) {
    const x = left.get(category) ?? [];
    const y = right.get(category) ?? [];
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

function clip(text) {
  return text.length > 600 ? text.slice(0, 600) + "…" : text;
}

module.exports = { compare };
