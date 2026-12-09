"use strict";

const fs = require("fs");
const path = require("path");

const native = requireBinding();

function transform(code, options) {
  return transformResult(native.transform(code, transformOptions(code, options)));
}

function transformOptions(code, options) {
  if (typeof code !== "string") {
    throw new TypeError("@solidjs/compiler transform() expects source code as a string");
  }
  return hostRoot(validateOptions(code, options));
}

function transformResult(result) {
  const diagnostics = result.diagnostics == null ? null : JSON.parse(result.diagnostics);
  const identityRead = result.identity != null || result.identityRead === true;
  if (result.error != null) {
    throw compileError(result.error, diagnostics ?? []);
  }
  const output = {
    code: result.code,
    map: result.map ?? null
  };
  // Preserve the established JSX result shape. Native TSRX transforms always
  // return a CSS string (including `""` when no styles are present), which
  // makes the sidecar fields a route-specific extension.
  if (result.css != null) {
    output.css = result.css;
    output.cssHash = result.cssHash ?? null;
  }
  // Warnings, only when there are any (the result keeps its established shape otherwise).
  if (diagnostics != null) {
    output.diagnostics = diagnostics;
  }
  // A check whose outcome rests on Solid's identity where the host can still ask
  // (`render.aliases`' `solidAsk`, read as kept) reported something: the diagnostics hold only
  // if its resolver keeps Solid's packages in place, else the host checks again with the entry
  // opaque; those checks' errors failed nothing.
  if (identityRead) {
    Object.defineProperty(output, "identityRead", { value: true, enumerable: false });
  }
  return output;
}

// A compile error: the message as before, with the error's stable `code` and its diagnostics
// (the error first, with its range and fix suggestions).
function compileError(message, diagnostics) {
  const error = new Error(message);
  if (diagnostics.length > 0) {
    error.code = diagnostics[0].code;
  }
  error.diagnostics = diagnostics;
  return error;
}

// The compile runs on the libuv thread pool (native `transformAsync`), so concurrent calls
// compile in parallel; option errors still reject, as before.
function transformAsync(code, options) {
  if (typeof native.transformAsync !== "function") {
    return Promise.resolve().then(() => transform(code, options));
  }
  let nativeOptions;
  try {
    nativeOptions = transformOptions(code, options);
  } catch (error) {
    return Promise.reject(error);
  }
  return native
    .transformAsync(code, nativeOptions)
    .then(([code, map, css, cssHash, diagnostics, error, identity]) =>
      transformResult({ code, map, css, cssHash, diagnostics, error, identity })
    );
}

// The Vite dev server's project store (ARCHITECTURE.md D10, `types.d.ts`): the modules Vite
// transforms, recorded from their own compiles, with the cross-module rules over Vite's
// resolution. `null` from `createDevProject` when the binding predates it.
class DevProject {
  constructor(rules, options) {
    const serverDirective = options?.serverDirective;
    if (serverDirective !== undefined && (typeof serverDirective !== "string" || !serverDirective)) {
      throw new TypeError("@solidjs/compiler createDevProject `serverDirective` must be a non-empty string");
    }
    // `aliases`: the bundler's (`render.aliases`' form, without a plugin hook's entry), for
    // Solid's identity alone: a cross-module report resting on a module they leave unproven
    // is not reported, as the compiles' checks are silent there.
    const aliases = options?.aliases;
    // `projectRoot`: the project's root, whose own files the store reads as `solid-check` reads
    // its root's (see `transform`'s `projectRoot`).
    const projectRoot = options?.projectRoot;
    this.native = new native.DevProject(
      rules ?? { "solid/no-accessor-as-prop": "warn" },
      serverDirective,
      aliases === undefined ? undefined : validateRender({ aliases }),
      projectRoot === undefined ? undefined : validateProjectRoot(projectRoot)
    );
  }

  // `transformAsync`, recording the module at `path` in the store; the result also says how
  // (`store`: "observed", "loaded", "current" or "none").
  transformAsync(code, options, path) {
    let nativeOptions;
    try {
      nativeOptions = transformOptions(code, options);
    } catch (error) {
      return Promise.reject(error);
    }
    return this.native
      .transformAsync(code, nativeOptions, path ?? null)
      .then(([code, map, css, cssHash, diagnostics, error, store, identity]) => {
        const output = transformResult({ code, map, css, cssHash, diagnostics, error, identity });
        Object.defineProperty(output, "store", { value: store, enumerable: false });
        return output;
      });
  }

  updateAsync(path, text) {
    return this.native.updateAsync(path, text);
  }

  holds(path, text) {
    return this.native.holds(path, text ?? null);
  }

  remove(path) {
    return this.native.remove(path);
  }

  resolveAll() {
    this.native.resolveAll();
  }

  answer(answers) {
    this.native.answer(answers);
  }

  unloadable(paths) {
    this.native.unloadable(paths);
  }

  drain() {
    return JSON.parse(this.native.drain());
  }

  text(path) {
    return typeof this.native.text === "function" ? this.native.text(path) : null;
  }

  diagnostics(path) {
    const json = this.native.diagnostics(path);
    return json == null ? null : JSON.parse(json);
  }

  exports(path) {
    const json = this.native.exports(path);
    return json == null ? null : JSON.parse(json);
  }

  stats() {
    return JSON.parse(this.native.stats());
  }
}

function createDevProject(rules, options) {
  if (typeof native.DevProject !== "function") return null;
  return new DevProject(rules, options);
}

// The compiler's facts about a module (ARCHITECTURE.md D4): `transform`'s options (its `passes`
// ignored) plus `refresh` and `componentShapes`; parse and analysis only. The native side returns one JSON string.
function analyze(code, options) {
  if (typeof code !== "string") {
    throw new TypeError("@solidjs/compiler analyze() expects source code as a string");
  }
  if (typeof native.analyze !== "function") {
    throw new Error("@solidjs/compiler analyze() needs a binding built with it");
  }
  let refresh = false;
  let componentShapes = false;
  let transformOptions = options;
  if (options != null && typeof options === "object" && !Array.isArray(options)) {
    const {
      refresh: refreshOption,
      componentShapes: shapesOption,
      passes: _passes,
      ...rest
    } = options;
    if (refreshOption !== undefined && typeof refreshOption !== "boolean") {
      throw new TypeError("@solidjs/compiler analyze() `refresh` option must be boolean");
    }
    if (shapesOption !== undefined && typeof shapesOption !== "boolean") {
      throw new TypeError("@solidjs/compiler analyze() `componentShapes` option must be boolean");
    }
    refresh = refreshOption === true;
    componentShapes = shapesOption === true;
    transformOptions = rest;
  }
  const result = JSON.parse(
    native.analyze(
      code,
      hostRoot(validateOptions(code, transformOptions)),
      refresh,
      componentShapes
    )
  );
  if (result.error != null) {
    throw compileError(result.error, result.diagnostics ?? []);
  }
  return result;
}

// Lint rules on the compiler's own analysis (ARCHITECTURE.md D6): `transform`'s options (its
// `passes` and `checks` ignored) plus `rules` (eslint-plugin-solid's configuration;
// `solid/v2-strict` when absent); parse and analysis only. The native side returns one JSON
// string.
function check(code, options) {
  if (typeof code !== "string") {
    throw new TypeError("@solidjs/compiler check() expects source code as a string");
  }
  if (typeof native.check !== "function") {
    throw new Error("@solidjs/compiler check() needs a binding built with it");
  }
  let rules;
  let transformOptions = options;
  if (options != null && typeof options === "object" && !Array.isArray(options)) {
    const { rules: rulesOption, passes: _passes, checks: _checks, ...rest } = options;
    if (rulesOption !== undefined) {
      rules = serializeCheckRules(rulesOption, "rules");
    }
    transformOptions = rest;
  }
  const result = JSON.parse(
    native.check(code, hostRoot(validateOptions(code, transformOptions)), rules)
  );
  if (result.error != null) {
    throw compileError(result.error, result.diagnostics ?? []);
  }
  return result.diagnostics;
}

function checkRules() {
  if (typeof native.checkRules !== "function") return [];
  return native.checkRules().map(([id, description]) => ({ id, description }));
}

// Whether TypeScript checks the JavaScript file at `path` with no pragma: `true` when a
// program with `checkJs` includes it, `false` when no JSON file of the workspace's repository
// (`setConfigRoots`) sets `checkJs` and the search was complete, `null` when it cannot be told (what `transform`'s and
// `check`'s `checkJs` take). `null` with a binding that predates it.
function checksJs(path) {
  if (typeof path !== "string") {
    throw new TypeError("@solidjs/compiler checksJs() expects a file path as a string");
  }
  if (typeof native.checksJs !== "function") return null;
  return native.checksJs(path);
}

// The directories whose configs are the workspace's TypeScript programs (`checksJs`), and for a
// live host (a dev server) the directories whose file events it passes to `invalidateConfigs`.
function setConfigRoots(roots, observed) {
  const directories = (value) => Array.isArray(value) && value.every((root) => typeof root === "string");
  if (!directories(roots) || (observed != null && !directories(observed))) {
    throw new TypeError("@solidjs/compiler setConfigRoots() expects arrays of directories");
  }
  if (typeof native.setConfigRoots === "function") native.setConfigRoots(roots, observed ?? null);
}

// Reads the workspace's configs (`setConfigRoots`) on a thread of their own, for a host that
// will ask (`checksJs`) soon: the first question waits only for what is left of the read.
function prefetchConfigs() {
  if (typeof native.prefetchConfigs === "function") native.prefetchConfigs();
}

// Files or directories changed on disk: one that can change what the configs say (a config, a
// file one extends, a JSON file that now names an option, a marker, a directory moved in or out)
// makes `checksJs` read every config again; whether it will. A binding that predates the answer
// answers `true`.
function invalidateConfigs(paths) {
  if (!Array.isArray(paths) || paths.some((path) => typeof path !== "string")) {
    throw new TypeError("@solidjs/compiler invalidateConfigs() expects an array of file paths");
  }
  if (typeof native.invalidateConfigs !== "function") return false;
  return native.invalidateConfigs(paths) !== false;
}

// A lint rule configuration (`checks`' forms) as the levels of the rules it turns on (`rules`;
// split into `compileRules`, single-file, and `projectRules`, cross-module) and the warnings it
// raises (options no rule reads). Throws on an unknown preset, rule or level. `null` with a
// binding that predates presets.
function resolveChecks(config) {
  if (typeof native.resolveChecks !== "function") return null;
  const value = config === true ? true : serializeCheckRules(config, "checks");
  return JSON.parse(native.resolveChecks(value));
}

// `checks` or `rules` as the native side takes it: eslint-plugin-solid's configuration as JSON
// (a preset name or an array of them, `{ extends, rules }`, or a map of rule ids to levels);
// the native side checks the names and levels.
function serializeCheckRules(value, name) {
  const preset = typeof value === "string";
  const list = Array.isArray(value) && value.every((item) => typeof item === "string");
  const object = typeof value === "object" && value != null && !Array.isArray(value);
  if (!preset && !list && !object) {
    throw new TypeError(
      `@solidjs/compiler \`${name}\` option must be ${name === "checks" ? "a boolean, " : ""}a preset name, an array of preset names, { extends, rules } or an object of rule levels`
    );
  }
  return JSON.stringify(value);
}

// The process's analysis cache (ARCHITECTURE.md D3): `null` when it is off (the default;
// `SOLID_COMPILER_CACHE=1` turns it on) or the binding predates it.
function analysisCacheStats() {
  return typeof native.analysisCacheStats === "function" ? native.analysisCacheStats() : null;
}

function clearAnalysisCache() {
  if (typeof native.clearAnalysisCache === "function") native.clearAnalysisCache();
}

function projectTsrxForTypecheck(code, options) {
  if (typeof code !== "string") {
    throw new TypeError(
      "@solidjs/compiler projectTsrxForTypecheck() expects source code as a string"
    );
  }
  const nativeOptions = validateTypecheckProjectionOptions(options);
  const result = native.projectTsrxForTypecheck(code, nativeOptions);
  return {
    code: result.code,
    map: result.map,
    mappings: result.mappings,
    css: result.css,
    cssHash: result.cssHash ?? null,
    embeddedRegions: result.embeddedRegions,
    error: result.error ?? null
  };
}

function validateTypecheckProjectionOptions(options) {
  if (options == null) return options;
  if (typeof options !== "object" || Array.isArray(options)) {
    throw new TypeError(
      "@solidjs/compiler projectTsrxForTypecheck() expects options to be an object"
    );
  }
  for (const key of Object.keys(options)) {
    if (key !== "filename") {
      throw new Error(`@solidjs/compiler received unknown option \`${key}\``);
    }
  }
  if (options.filename !== undefined && typeof options.filename !== "string") {
    throw new TypeError("@solidjs/compiler `filename` option must be a string");
  }
  return options;
}

function transformDirectives(code, options) {
  const result = native.transformDirectives(code, directivesOptions(code, options));
  return {
    code: result.code,
    map: result.map ?? null,
    valid: result.valid,
    functions: result.functions
  };
}

function directivesOptions(code, options) {
  if (typeof code !== "string") {
    throw new TypeError("@solidjs/compiler transformDirectives() expects source code as a string");
  }
  return hostRoot(validateDirectivesOptions(options));
}

// The passes' async forms run on the libuv thread pool (native async tasks), as
// `transformAsync` does; a binding without them runs the sync pass after a microtask.
function transformDirectivesAsync(code, options) {
  if (typeof native.transformDirectivesAsync !== "function") {
    return Promise.resolve().then(() => transformDirectives(code, options));
  }
  return nativeAsync(() =>
    native.transformDirectivesAsync(code, directivesOptions(code, options))
  ).then(([[code, map, valid], ...functions]) => ({
    code,
    map: map ?? null,
    valid: valid != null,
    functions: functions.map(([id, name, ...exports]) => ({ id, name, exports }))
  }));
}

// A native async call: option errors (thrown while building its arguments) reject.
function nativeAsync(call) {
  try {
    return call();
  } catch (error) {
    return Promise.reject(error);
  }
}

// The `[code, map]` a native pass task resolves to, as the sync pass returns it.
function codeAndMap([code, map]) {
  return { code, map: map ?? null };
}

function transformLazy(code, options) {
  const result = native.transformLazy(code, lazyOptions(code, options));
  return {
    code: result.code,
    map: result.map ?? null
  };
}

function lazyOptions(code, options) {
  if (typeof code !== "string") {
    throw new TypeError("@solidjs/compiler transformLazy() expects source code as a string");
  }
  return validateLazyOptions(options);
}

function transformLazyAsync(code, options) {
  if (typeof native.transformLazyAsync !== "function") {
    return Promise.resolve().then(() => transformLazy(code, options));
  }
  return nativeAsync(() => native.transformLazyAsync(code, lazyOptions(code, options))).then(
    codeAndMap
  );
}

function transformRefresh(code, options) {
  const result = native.transformRefresh(code, refreshOptions(code, options));
  return {
    code: result.code,
    map: result.map ?? null
  };
}

function refreshOptions(code, options) {
  if (typeof code !== "string") {
    throw new TypeError("@solidjs/compiler transformRefresh() expects source code as a string");
  }
  return hostRoot(validateRefreshOptions(options));
}

function transformRefreshAsync(code, options) {
  if (typeof native.transformRefreshAsync !== "function") {
    return Promise.resolve().then(() => transformRefresh(code, options));
  }
  return nativeAsync(() => native.transformRefreshAsync(code, refreshOptions(code, options))).then(
    codeAndMap
  );
}

function transformSourceNames(code, options) {
  const result = native.transformSourceNames(code, sourceNamesOptions(code, options));
  return {
    code: result.code,
    map: result.map ?? null
  };
}

function sourceNamesOptions(code, options) {
  if (typeof code !== "string") {
    throw new TypeError("@solidjs/compiler transformSourceNames() expects source code as a string");
  }
  return hostRoot(validateSourceNamesOptions(options));
}

function transformSourceNamesAsync(code, options) {
  if (typeof native.transformSourceNamesAsync !== "function") {
    return Promise.resolve().then(() => transformSourceNames(code, options));
  }
  return nativeAsync(() => native.transformSourceNamesAsync(code, sourceNamesOptions(code, options))).then(
    codeAndMap
  );
}

const sourceNamesOptionKeys = new Set(["filename", "locations", "root", "sourceMap"]);

function validateSourceNamesOptions(options) {
  if (options == null) return options;
  if (typeof options !== "object" || Array.isArray(options)) {
    throw new TypeError("@solidjs/compiler transformSourceNames() expects options to be an object");
  }

  const nativeOptions = {};
  for (const [key, value] of Object.entries(options)) {
    if (!sourceNamesOptionKeys.has(key)) {
      throw new Error(`@solidjs/compiler received unknown option \`${key}\``);
    }
    if ((key === "filename" || key === "root") && typeof value !== "string") {
      throw new TypeError(`@solidjs/compiler \`${key}\` option must be a string`);
    }
    if ((key === "sourceMap" || key === "locations") && typeof value !== "boolean") {
      throw new TypeError(`@solidjs/compiler \`${key}\` option must be boolean`);
    }
    nativeOptions[key] = value;
  }
  return nativeOptions;
}

const lazyOptionKeys = new Set(["filename", "sourceMap"]);

function validateLazyOptions(options) {
  if (options == null) return options;
  if (typeof options !== "object" || Array.isArray(options)) {
    throw new TypeError("@solidjs/compiler transformLazy() expects options to be an object");
  }

  const nativeOptions = {};
  for (const [key, value] of Object.entries(options)) {
    if (!lazyOptionKeys.has(key)) {
      throw new Error(`@solidjs/compiler received unknown option \`${key}\``);
    }
    if (key === "filename" && typeof value !== "string") {
      throw new TypeError("@solidjs/compiler `filename` option must be a string");
    }
    if (key === "sourceMap" && typeof value !== "boolean") {
      throw new TypeError("@solidjs/compiler `sourceMap` option must be boolean");
    }
    nativeOptions[key] = value;
  }
  return nativeOptions;
}

const refreshOptionKeys = new Set([
  "filename",
  "root",
  "bundler",
  "fixRender",
  "granular",
  "jsx",
  "importSource",
  "sourceMap"
]);

// The runtime modes `solid-js/refresh` knows (its `RuntimeType`).
const refreshBundlers = new Set(["vite", "standard"]);

function validateRefreshOptions(options) {
  if (options == null) return options;
  if (typeof options !== "object" || Array.isArray(options)) {
    throw new TypeError("@solidjs/compiler transformRefresh() expects options to be an object");
  }

  const nativeOptions = {};
  for (const [key, value] of Object.entries(options)) {
    if (!refreshOptionKeys.has(key)) {
      throw new Error(`@solidjs/compiler received unknown option \`${key}\``);
    }
    if (
      (key === "filename" || key === "root" || key === "importSource") &&
      typeof value !== "string"
    ) {
      throw new TypeError(`@solidjs/compiler \`${key}\` option must be a string`);
    }
    if (
      (key === "fixRender" || key === "granular" || key === "sourceMap") &&
      typeof value !== "boolean"
    ) {
      throw new TypeError(`@solidjs/compiler \`${key}\` option must be boolean`);
    }
    if (key === "bundler" && !refreshBundlers.has(value)) {
      throw new TypeError('@solidjs/compiler `bundler` option must be "vite" or "standard"');
    }
    if (key === "jsx") {
      // The Babel plugin's JSX-granularity mode (its default!) is not
      // ported; only the vite-plugin-solid configuration (`jsx: false`) is.
      if (value !== false) {
        throw new Error(
          "@solidjs/compiler transformRefresh() does not support `jsx: true` yet; pass `jsx: false`"
        );
      }
      nativeOptions.jsx = false;
      continue;
    }
    nativeOptions[key] = value;
  }
  return nativeOptions;
}

const directivesOptionKeys = new Set([
  "filename",
  "root",
  "mode",
  "env",
  "directive",
  "sourceMap",
  "register",
  "create"
]);

function validateDirectivesOptions(options) {
  if (options == null || typeof options !== "object" || Array.isArray(options)) {
    throw new TypeError("@solidjs/compiler transformDirectives() expects options to be an object");
  }

  const nativeOptions = {};
  for (const [key, value] of Object.entries(options)) {
    if (!directivesOptionKeys.has(key)) {
      throw new Error(`@solidjs/compiler received unknown option \`${key}\``);
    }
    if (key === "mode") {
      if (value !== "server" && value !== "client") {
        throw new TypeError('@solidjs/compiler `mode` option must be "server" or "client"');
      }
    }
    if (key === "env") {
      if (value !== "production" && value !== "development") {
        throw new TypeError('@solidjs/compiler `env` option must be "production" or "development"');
      }
    }
    if (key === "register" || key === "create") {
      validateImportDefinition(key, value);
    }
    nativeOptions[key] = value;
  }
  if (typeof nativeOptions.filename !== "string") {
    throw new TypeError("@solidjs/compiler transformDirectives() requires `filename`");
  }
  return nativeOptions;
}

function validateImportDefinition(key, value) {
  if (typeof value !== "object" || value == null || Array.isArray(value)) {
    throw new TypeError(`@solidjs/compiler \`${key}\` option must be an object`);
  }
  for (const nested of Object.keys(value)) {
    if (nested !== "kind" && nested !== "name" && nested !== "source") {
      throw new Error(`@solidjs/compiler received unknown \`${key}\` option \`${nested}\``);
    }
  }
  if (typeof value.source !== "string") {
    throw new TypeError(`@solidjs/compiler \`${key}.source\` must be a string`);
  }
  if (value.kind != null && value.kind !== "named" && value.kind !== "default") {
    throw new TypeError(`@solidjs/compiler \`${key}.kind\` must be "named" or "default"`);
  }
}

const nativeOptionKeys = new Set([
  "filename",
  "root",
  "moduleName",
  "generate",
  "hydratable",
  "dev",
  "sourceNames",
  "sourceMap",
  "contextToCustomElements",
  "delegateEvents",
  "delegatedEvents",
  "omitQuotes",
  "omitAttributeSpacing",
  "inlineStyles",
  "effectWrapper",
  "wrapConditionals",
  "lowerShow",
  "memoWrapper",
  "requireImportSource",
  "validate",
  "staticMarker",
  "omitNestedClosingTags",
  "omitLastClosingTag",
  "hoistProps",
  "builtIns",
  "renderers",
  "serverDirective"
]);

function validateOptions(code, options) {
  if (options == null) return options;
  if (typeof options !== "object" || Array.isArray(options)) {
    throw new TypeError("@solidjs/compiler transform() expects options to be an object");
  }

  const nativeOptions = {};
  for (const [key, value] of Object.entries(options)) {
    if (key === "effectWrapper" || key === "memoWrapper") {
      if (typeof value !== "string" && typeof value !== "boolean") {
        throw new TypeError(
          `@solidjs/compiler \`${key}\` option must be a string import name or false`
        );
      }
      nativeOptions[key] = value;
      continue;
    }
    if (key === "requireImportSource") {
      if (value !== false && typeof value !== "string") {
        throw new TypeError(
          "@solidjs/compiler `requireImportSource` option must be false or a string"
        );
      }
      if (value !== false) nativeOptions.requireImportSource = value;
      continue;
    }
    if (key === "serverDirective") {
      if (value !== false && (typeof value !== "string" || value === "")) {
        throw new TypeError(
          "@solidjs/compiler `serverDirective` option must be false or a non-empty string"
        );
      }
      nativeOptions.serverDirective = value;
      continue;
    }
    if (key === "wrapConditionals") {
      if (typeof value !== "boolean") {
        throw new TypeError("@solidjs/compiler `wrapConditionals` option must be boolean");
      }
      nativeOptions.wrapConditionals = value;
      continue;
    }
    if (key === "lowerShow") {
      if (typeof value !== "boolean") {
        throw new TypeError("@solidjs/compiler `lowerShow` option must be boolean");
      }
      nativeOptions.lowerShow = value;
      continue;
    }
    if (key === "validate") {
      if (typeof value !== "boolean") {
        throw new TypeError("@solidjs/compiler `validate` option must be boolean");
      }
      nativeOptions.validate = value;
      continue;
    }
    if (key === "sourceNames") {
      validateSourceNames(value);
      nativeOptions.sourceNames = value;
      continue;
    }
    // Removed with binding slots (2026-10-16). Still accepted, and ignored,
    // because @solidjs/vite-plugin passes it for server-component builds.
    if (key === "serverComponents") continue;
    if (key === "root") {
      if (typeof value !== "string") {
        throw new TypeError("@solidjs/compiler `root` option must be a string");
      }
      nativeOptions.root = value;
      continue;
    }
    if (key === "passes") {
      nativeOptions.passes = validatePasses(value);
      continue;
    }
    if (key === "checkJs") {
      // `null` (what `checksJs` answers when the programs are not known): unknown.
      if (value === null || value === undefined) continue;
      if (typeof value !== "boolean") {
        throw new TypeError("@solidjs/compiler `checkJs` option must be boolean or null");
      }
      nativeOptions.checkJs = value;
      continue;
    }
    if (key === "render") {
      nativeOptions.render = validateRender(value);
      continue;
    }
    if (key === "projectRoot") {
      nativeOptions.projectRoot = validateProjectRoot(value);
      continue;
    }
    if (key === "checks") {
      nativeOptions.checks = typeof value === "boolean" ? value : serializeCheckRules(value, "checks");
      continue;
    }
    if (nativeOptionKeys.has(key)) {
      if (key === "renderers") validateRenderers(value);
      nativeOptions[key] = value;
      continue;
    }
    throw new Error(`@solidjs/compiler received unknown option \`${key}\``);
  }
  return nativeOptions;
}

// `projectRoot`: the project's root, whose own files (manifests, stylesheets) the binding reads
// for the lint rules as `solid-check` reads its root's. Absolute, so a binding that cannot see
// this process's working directory (WASI) reads the same files.
function validateProjectRoot(value) {
  if (typeof value !== "string" || !value) {
    throw new TypeError("@solidjs/compiler `projectRoot` option must be a non-empty string");
  }
  return path.resolve(value);
}

// The facts read for every `projectRoot` (its manifests, stylesheets, pages, modules) are read
// again on the next compile that names one.
function invalidateProjectFacts() {
  if (typeof native.invalidateProjectFacts === "function") native.invalidateProjectFacts();
}

// A file event: the facts of each root it may move are read again on the next compile (an edit
// that moves nothing keeps them). A binding that predates it drops every root's facts for a
// file the scan may read.
function projectFileChanged(file, createdOrRemoved = false) {
  if (typeof file !== "string" || file === "") {
    throw new TypeError("@solidjs/compiler `projectFileChanged` takes a file path");
  }
  if (typeof native.projectFileChanged === "function") {
    return native.projectFileChanged(file, !!createdOrRemoved);
  }
  invalidateProjectFacts();
  return true;
}

// `render`: what the host knows of the project beyond the compile (the lint rules read it).
function validateRender(value) {
  if (typeof value !== "object" || value == null || Array.isArray(value)) {
    throw new TypeError("@solidjs/compiler `render` option must be an object");
  }
  const render = {};
  for (const [key, field] of Object.entries(value)) {
    if (field === undefined) continue;
    if (key === "serverRender") {
      if (typeof field !== "boolean") {
        throw new TypeError("@solidjs/compiler `render.serverRender` must be boolean");
      }
      render.serverRender = field;
    } else if (key === "serverInstallsDom") {
      if (typeof field !== "boolean") {
        throw new TypeError("@solidjs/compiler `render.serverInstallsDom` must be boolean");
      }
      render.serverInstallsDom = field;
    } else if (key === "spellChecker") {
      if (typeof field !== "boolean") {
        throw new TypeError("@solidjs/compiler `render.spellChecker` must be boolean");
      }
      render.spellChecker = field;
    } else if (key === "serverRuntime") {
      if (typeof field !== "string" || !field) {
        throw new TypeError("@solidjs/compiler `render.serverRuntime` must be a non-empty string");
      }
      render.serverRuntime = field;
    } else if (key === "aliases") {
      // In order. A string `find` is kept; a RegExp one goes as its source and flags (the
      // checker reads what it can match off them); `{ opaque: true }`, or an entry with a
      // `customResolver`, is one the host cannot describe: it may send any import anywhere.
      // `{ opaque: true, solidAsk: true }` is one the host can ask its own resolver about
      // (a plugin's `resolveId`), read as keeping Solid's packages in place: the result's
      // `identityRead` says whether a check whose outcome rests on that reported something.
      if (
        !Array.isArray(field) ||
        !field.every(
          (alias) =>
            alias != null &&
            (alias.opaque === true ||
              ((typeof alias.find === "string" || alias.find instanceof RegExp) &&
                typeof alias.replacement === "string"))
        )
      ) {
        throw new TypeError(
          "@solidjs/compiler `render.aliases` must be an array of { find: string | RegExp, replacement: string } or { opaque: true }"
        );
      }
      render.aliases = field.map(({ find, replacement, opaque, solidAsk, customResolver }) =>
        opaque === true && solidAsk === true && find == null && customResolver == null
          ? { opaque: true, solidAsk: true }
          : opaque === true || customResolver != null
          ? { opaque: true }
          : typeof find === "string"
            ? { find, replacement }
            : { regex: find.source, flags: find.flags }
      );
    } else {
      throw new Error(`@solidjs/compiler received unknown \`render\` option \`${key}\``);
    }
  }
  return render;
}

// `transform`'s `passes`: `transformRefresh`'s options, less the ones `transform` gives.
const passRefreshOptionKeys = new Set(["bundler", "fixRender", "granular", "importSource"]);

function validatePasses(value) {
  if (typeof value !== "object" || value == null || Array.isArray(value)) {
    throw new TypeError("@solidjs/compiler `passes` option must be an object");
  }
  const passes = {};
  for (const [pass, enabled] of Object.entries(value)) {
    if (pass === "sourceNames") {
      if (enabled === false) continue;
      const options = enabled === true ? {} : enabled;
      if (typeof options !== "object" || options == null || Array.isArray(options)) {
        throw new TypeError("@solidjs/compiler `passes.sourceNames` must be boolean or an object");
      }
      for (const [key, value] of Object.entries(options)) {
        if (key !== "locations") {
          throw new Error(
            `@solidjs/compiler received unknown \`passes.sourceNames\` option \`${key}\``
          );
        }
        if (typeof value !== "boolean") {
          throw new TypeError("@solidjs/compiler `passes.sourceNames.locations` must be boolean");
        }
      }
      passes.sourceNames = { ...options };
    } else if (pass === "lazy") {
      if (typeof enabled !== "boolean") {
        throw new TypeError("@solidjs/compiler `passes.lazy` must be boolean");
      }
      passes.lazy = enabled;
    } else if (pass === "refresh") {
      if (enabled === false) continue;
      const options = enabled === true ? {} : enabled;
      if (typeof options !== "object" || options == null || Array.isArray(options)) {
        throw new TypeError("@solidjs/compiler `passes.refresh` must be boolean or an object");
      }
      for (const key of Object.keys(options)) {
        if (!passRefreshOptionKeys.has(key)) {
          throw new Error(
            `@solidjs/compiler received unknown \`passes.refresh\` option \`${key}\``
          );
        }
      }
      passes.refresh = validateRefreshOptions(options);
    } else {
      throw new Error(`@solidjs/compiler received unknown pass \`${pass}\``);
    }
  }
  return passes;
}

const sourceNameKinds = new Set(["components", "bindings", "locations"]);

function validateSourceNames(value) {
  if (typeof value === "boolean") return;
  if (typeof value !== "object" || value == null || Array.isArray(value)) {
    throw new TypeError("@solidjs/compiler `sourceNames` option must be boolean or an object");
  }
  for (const [kind, enabled] of Object.entries(value)) {
    if (!sourceNameKinds.has(kind)) {
      throw new Error(`@solidjs/compiler received unknown \`sourceNames\` kind \`${kind}\``);
    }
    if (typeof enabled !== "boolean") {
      throw new TypeError(`@solidjs/compiler \`sourceNames.${kind}\` must be boolean`);
    }
  }
}

function validateRenderers(renderers) {
  if (renderers == null) return;
  if (!Array.isArray(renderers)) {
    throw new TypeError("@solidjs/compiler `renderers` option must be an array");
  }

  for (const renderer of renderers) {
    if (typeof renderer !== "object" || renderer == null || Array.isArray(renderer)) {
      throw new TypeError("@solidjs/compiler renderer entries must be objects");
    }
    for (const key of Object.keys(renderer)) {
      if (key !== "name" && key !== "moduleName" && key !== "elements") {
        throw new Error(`@solidjs/compiler received unknown renderer option \`${key}\``);
      }
    }
    if (renderer.name !== "dom") {
      throw new Error(
        "@solidjs/compiler dynamic renderers only support the `dom` renderer override"
      );
    }
  }
}

function platformArchSuffix() {
  const { platform, arch } = process;
  if (platform === "darwin" && (arch === "x64" || arch === "arm64")) return `darwin-${arch}`;
  if (platform === "linux" && (arch === "x64" || arch === "arm64")) return `linux-${arch}-gnu`;
  if (platform === "win32" && arch === "x64") return "win32-x64-msvc";
  return null;
}

function tryPackage(packageName) {
  try {
    return { binding: require(packageName) };
  } catch (error) {
    if (isMissingPackage(error, packageName)) return { missing: true };
    return { error };
  }
}

// The binding makes `filename` relative to `root` (`loc` paths, directive
// hashes), resolving both against its own working directory. A WASI binding
// cannot see the host's (it starts at `/`), so hand it a `root` that needs
// none: absolute beside an absolute filename (the working directory when
// unset), relative beside a relative one. The result is unchanged on a native
// binding.
function hostRoot(nativeOptions) {
  if (nativeOptions == null || typeof nativeOptions.filename !== "string") return nativeOptions;
  const { filename, root } = nativeOptions;
  if (path.isAbsolute(filename)) {
    nativeOptions.root = path.resolve(root ?? ".");
  } else if (root !== undefined && path.isAbsolute(root)) {
    nativeOptions.root = path.relative(process.cwd(), root) || ".";
  }
  return nativeOptions;
}

function requireBinding() {
  const explicit = process.env.SOLID_COMPILER_NATIVE;
  if (explicit) return require(explicit);

  const forceWasi = process.env.NAPI_RS_FORCE_WASI;
  if (forceWasi === "true" || forceWasi === "error") {
    const wasi = requireWasi();
    if (wasi) return wasi;
    if (forceWasi === "error") {
      throw new Error("WASI binding not found and NAPI_RS_FORCE_WASI is set to error");
    }
  }

  let nativeError;
  const suffix = platformArchSuffix();

  // Local builds first: the published package ships no local binary (see
  // "files"), so a `compiler.node` next to this file can only be a
  // development build — which must shadow the installed platform package,
  // or the monorepo's own tests silently run against the last release.
  const localCandidates = [];
  if (suffix) localCandidates.push(`compiler.${suffix}.node`);
  localCandidates.push("compiler.node");
  for (const file of localCandidates) {
    const full = path.join(__dirname, file);
    if (fs.existsSync(full)) {
      try {
        return require(full);
      } catch (error) {
        // A present-but-unloadable dev build is an error, not a fallback:
        // degrading to the published binary would silently test stale code.
        error.message += `\nA local development build (${file}) exists but could not be loaded. Rebuild with \`pnpm run build:debug\` or delete it to use the installed @yumemi-thomas/solid-toolchain-compiler-* package.`;
        throw error;
      }
    }
  }

  if (suffix) {
    const next = tryPackage(`@yumemi-thomas/solid-toolchain-compiler-${suffix}`);
    if (next.binding) return next.binding;
    if (next.error) nativeError = next.error;
  }

  const wasi = requireWasi();
  if (wasi) return wasi;

  if (nativeError) {
    nativeError.message +=
      "\nThe native binding could not be loaded and the optional " +
      "@yumemi-thomas/solid-toolchain-compiler-wasm32-wasi fallback is not installed.";
    throw nativeError;
  }

  throw new Error(
    `Could not find an @solidjs/compiler binding for ${process.platform}-${process.arch}` +
      (suffix
        ? ` (expected @yumemi-thomas/solid-toolchain-compiler-${suffix}, @yumemi-thomas/solid-toolchain-compiler-wasm32-wasi, or a local build)`
        : " (no prebuilt binary is published for this platform)") +
      ". Install with WASM support or run `pnpm run build` in packages/compiler."
  );
}

function requireWasi() {
  const next = tryPackage("@yumemi-thomas/solid-toolchain-compiler-wasm32-wasi");
  if (next.binding) return next.binding;
  if (next.error) throw next.error;

  const localWasi = path.join(__dirname, "compiler.wasi.cjs");
  if (fs.existsSync(localWasi)) return require(localWasi);
  return null;
}

function isMissingPackage(error, packageName) {
  return (
    error &&
    error.code === "MODULE_NOT_FOUND" &&
    typeof error.message === "string" &&
    error.message.includes(`'${packageName}'`)
  );
}

module.exports = {
  analyze,
  createDevProject,
  check,
  checkRules,
  checksJs,
  setConfigRoots,
  prefetchConfigs,
  invalidateConfigs,
  invalidateProjectFacts,
  projectFileChanged,
  resolveChecks,
  analysisCacheStats,
  clearAnalysisCache,
  transform,
  transformAsync,
  projectTsrxForTypecheck,
  transformDirectives,
  transformDirectivesAsync,
  transformLazy,
  transformLazyAsync,
  transformRefresh,
  transformRefreshAsync,
  transformSourceNames,
  transformSourceNamesAsync
};
