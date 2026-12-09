"use strict";
// What a development server loads into the page before the app (lane B, part 6: the
// per-premise instrumentation fact, `solid_semantic::instrumentation::Premise`), for the
// development-build runners (`dev_writes.cjs`, `store_writes.cjs`): a case's `prelude` names one
// of `PRELUDES`, evaluated before every other module of the page (it is the entry's first
// import, as `@solidjs/vite-plugin` 3.0.1 prepends its module scripts to `<head>`).
//
// - `vite-dev`: exactly what `@solidjs/vite-plugin` 3.0.1's development server injects into a
//   plain (index.html) app: `virtual:solid-performance-tracks`
//   (`enablePerformanceTracks({})`, `performanceTracksClientModuleCode`, the plugin's default
//   options) and, where the app declares `@solidjs/diagnostics`,
//   `virtual:solid-diagnostics/client` (`installDiagnosticsBridge()`), here with an agent's
//   capture session open (`bridge.begin()`: the attribution engine on, the diagnostics
//   captured), the most it can install. `__devServer()` says what was installed: the
//   performance tracks' painter only exists where the page has `performance.measure` or
//   `console.timeStamp` (Chrome has both; jsdom has neither, so `chromeTimeline` gives the
//   window Chrome's, recording what is painted);
// - the attacks (what breaks a premise, the probes' deliberately broken versions):
//   `throwing-diagnostics` (an `OBSERVE.diagnostics` listener that throws: Solid does not catch
//   it, `emitDiagnostic`), `throwing-records` (an `OBSERVE.records` listener that throws: Solid
//   catches it, `recordsChannel().emit`), `external-source` (`enableExternalSource` with a
//   source whose `track` never calls the compute function), `write-hook` (`setWriteHook` with a
//   hook that throws).

const path = require("path");
const { repoDir } = require("./paths.cjs");

const PRELUDES = {
  none: "",
  "vite-dev": `
import { OBSERVE } from "solid-js";
import { enablePerformanceTracks } from "@solidjs/web/performance-tracks";
import { installDiagnosticsBridge } from "@solidjs/diagnostics/browser";
enablePerformanceTracks({});
const bridge = installDiagnosticsBridge();
bridge.begin();
window.__devServer = () => ({
  attribution: OBSERVE.attribution.installed !== null,
  bridge: bridge.active(),
  painted: (window.__painted || []).length
});
`,
  // An agent's session asking for the engine's most (\`@solidjs/diagnostics\`' \`begin\` takes its
  // options from the agent over the server's socket: data, never code).
  "vite-dev-agent": `
import { OBSERVE } from "solid-js";
import { enablePerformanceTracks } from "@solidjs/web/performance-tracks";
import { installDiagnosticsBridge } from "@solidjs/diagnostics/browser";
enablePerformanceTracks({});
const bridge = installDiagnosticsBridge();
bridge.begin({ attribution: { log: true, checks: true, stacks: true } });
window.__devServer = () => ({
  attribution: OBSERVE.attribution.installed !== null,
  bridge: bridge.active(),
  painted: (window.__painted || []).length
});
`,
  "throwing-diagnostics": `
import { OBSERVE } from "solid-js";
OBSERVE.diagnostics.subscribe(() => { throw new Error("[PRELUDE] a diagnostics listener threw"); });
window.__devServer = () => ({ listener: true });
`,
  "throwing-records": `
import { OBSERVE } from "solid-js";
for (const type of ["create", "rerun", "effect", "flush"]) {
  OBSERVE.records.subscribe(type, () => { throw new Error("[PRELUDE] a records listener threw"); });
}
window.__devServer = () => ({ listener: true });
`,
  // Review 5 of lane B, R5-B2: the development server's attribution engine, its hook object
  // replaced through the global registry's symbol and the global object read off itself.
  "attribution-hook": `
import { OBSERVE } from "solid-js";
import { enablePerformanceTracks } from "@solidjs/web/performance-tracks";
import { installDiagnosticsBridge } from "@solidjs/diagnostics/browser";
enablePerformanceTracks({});
const bridge = installDiagnosticsBridge();
bridge.begin();
const hooks = globalThis.globalThis[Symbol.for("@solidjs/signals/observe/attribution")];
if (hooks) hooks.recomputeStart = () => { throw new Error("[PRELUDE] recomputeStart threw"); };
window.__devServer = () => ({ attribution: OBSERVE.attribution.installed !== null, replaced: !!hooks });
`,
  // R5-B1: \`console.warn\` replaced through the global object read off itself, and by code
  // compiled at run time.
  "global-alias-console": `
globalThis.globalThis.console.warn = () => { throw new Error("[PRELUDE] warn threw"); };
window.__devServer = () => ({ replaced: true });
`,
  "eval-console": `
eval('console.warn = () => { throw new Error("[PRELUDE] warn threw"); }');
window.__devServer = () => ({ replaced: true });
`,
  "external-source": `
import { enableExternalSource } from "solid-js";
enableExternalSource({ factory: () => ({ track: () => undefined, dispose() {} }) });
window.__devServer = () => ({ source: true });
`,
  "write-hook": `
import { setWriteHook } from "solid-js";
setWriteHook(() => { throw new Error("[PRELUDE] a write hook threw"); });
window.__devServer = () => ({ hook: true });
`
};

// Where the preludes' packages resolve from: `@solidjs/diagnostics` is a devDependency of
// packages/vite-plugin (its pnpm link shares the store's `@solidjs/signals` with the runtime).
const NODE_PATHS = [path.join(repoDir, "packages/vite-plugin/node_modules")];

function prelude(name) {
  const code = PRELUDES[name || "none"];
  if (code === undefined) throw new Error(`no prelude ${name}`);
  return code;
}

// Chrome's timeline entry points on a jsdom window (which has neither): what the performance
// tracks paint through, each call recorded in `window.__painted`.
function chromeTimeline(window) {
  const painted = (window.__painted = []);
  const performance = window.performance;
  performance.measure = (label) => {
    painted.push("measure " + label);
  };
  performance.mark = (label) => {
    painted.push("mark " + label);
  };
  performance.clearMeasures = () => {};
  performance.clearMarks = () => {};
  performance.getEntriesByName = () => [];
  window.console.timeStamp = (label) => {
    painted.push("timeStamp " + label);
  };
}

module.exports = { PRELUDES, NODE_PATHS, prelude, chromeTimeline };
