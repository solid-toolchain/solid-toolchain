"use strict";
// Two runs' logs, compared per category (run.cjs names them): each category's entries must be
// equal as a sequence. One difference per differing category: the first entry where they part.

//
// `callsAsSet` (a fix check): the `calls` category compares the calls as a multiset, in no
// order, each counted exactly: a render-time `props.init()` called twice is a difference (#58).
// `readsOnce` (a fix check whose contract declares `reads`): a call with no arguments made while
// rendering (a stub getter's read) counts once however often it ran: a fix that moves a read into
// a tracked scope changes how often a getter runs, which is not behaviour (a pure read), but a
// new call, one more call with arguments, one more call a dispatched event's handler made
// (handlers run untracked: their counts are exact), or one with another `this` or arguments, is.
// Linear in the entries (counted in maps, not sorted).
// `callsOrdered` (a fix check whose contract does not declare `order`): then also the order of
// the calls that are not such reads, as a sequence.
//
// Every difference carries `digest`: a hash of the category's whole entries on both sides (in
// no order for multiset calls), so a pinned known difference is that difference exactly, and any
// other change in its category is a new one.
function compare(a, b, { callsAsSet = false, callsOrdered = false, readsOnce = false } = {}) {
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
      const difference =
        multisetDifference(x, y, readsOnce) ??
        (callsOrdered
          ? readsOnce
            ? sequenceDifference(x.filter(e => !isRead(e)), y.filter(e => !isRead(e)))
            : sequenceDifference(x, y)
          : null);
      if (difference) {
        differences.push({ category, ...difference, digest: digest([[...x].sort(), [...y].sort()]) });
      }
      continue;
    }
    const difference = sequenceDifference(x, y);
    if (difference) differences.push({ category, ...difference, digest: digest([x, y]) });
  }
  return differences;
}

// The first entry where two sequences part, with the one before in the first.
function sequenceDifference(x, y) {
  const length = Math.max(x.length, y.length);
  for (let index = 0; index < length; index++) {
    if (x[index] !== y[index]) {
      return {
        index,
        a: clip(x[index] ?? "(end)"),
        b: clip(y[index] ?? "(end)"),
        // Context: the entry before, in both.
        before: index > 0 ? clip(x[index - 1]) : null
      };
    }
  }
  return null;
}

// FNV-1a (32 bits) of the entries, as hex.
function digest(lists) {
  let hash = 0x811c9dc5;
  for (const list of lists) {
    for (const entry of list) {
      for (let at = 0; at < entry.length; at++) {
        hash ^= entry.charCodeAt(at);
        hash = Math.imul(hash, 0x01000193);
      }
      hash ^= 0x0a;
      hash = Math.imul(hash, 0x01000193);
    }
    hash ^= 0x1e;
    hash = Math.imul(hash, 0x01000193);
  }
  return (hash >>> 0).toString(16).padStart(8, "0");
}

// A read: a call with no arguments made while rendering, `call <path>() this=<this>` (the path
// itself may end in `()`); a dispatched handler's (`… (on <event>)`) is a call.
function isRead(entry) {
  if (!entry.startsWith("call ") || entry.endsWith(")") && entry.includes(" (on ")) return false;
  const at = entry.lastIndexOf(") this=");
  return at > 0 && entry[at - 1] === "(";
}

// Each side's calls counted (a read counted once under `readsOnce`). A difference names every call side A makes
// more often than side B, and every one side B makes more often than side A (`(none)` where there
// is none), each in its side's order. `index` is the first one's position.
function multisetDifference(x, y, readsOnce) {
  const counts = entries => {
    const map = new Map();
    for (const entry of entries) map.set(entry, readsOnce && isRead(entry) ? 1 : (map.get(entry) ?? 0) + 1);
    return map;
  };
  const left = counts(x);
  const right = counts(y);
  const excess = (entries, side, other) => {
    const found = [];
    let first = -1;
    const seen = new Set();
    for (let index = 0; index < entries.length; index++) {
      const entry = entries[index];
      if (seen.has(entry)) continue;
      seen.add(entry);
      const here = side.get(entry);
      const there = other.get(entry) ?? 0;
      if (here > there) {
        if (first < 0) first = index;
        found.push(here - there > 1 ? `${entry} ×${here - there}` : entry);
      }
    }
    return found.length ? { index: first, entry: found.join(" | ") } : null;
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
