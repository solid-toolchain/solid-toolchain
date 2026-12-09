/** The object form of `sourceNames`: which kinds of source name to carry into output. */
export interface SourceNamesOptions {
  /** Component owner labels: the tag as written, as `createComponent`'s third argument. */
  components?: boolean;
  /** Binding effect labels: the element and attribute (or hole) each compiled effect writes. */
  bindings?: boolean;
  /**
   * Source locations beside each emitted name: `file:line:col` (`filename`
   * relative to `root`, column 1-based) as `createComponent`'s fourth
   * argument and as `loc` after `name` in a binding's options. Only where
   * the name is emitted, and only with a `filename`.
   */
  locations?: boolean;
}

export interface TransformOptions {
  filename?: string;
  /**
   * Project root the `sourceNames.locations` paths (and `passes.refresh`'s
   * `location`s) are made relative to. Defaults to the working directory.
   */
  root?: string;
  /** Default `"@solidjs/web"`. */
  moduleName?: string;
  /**
   * Source syntax frontend, matching `@solidjs/babel-plugin`: `"auto"`
   * (default) routes `.tsrx` filenames through the TSRX frontend and
   * everything else through standard JSX; `"tsrx"` and `"jsx"` force a
   * frontend regardless of filename. TSRX support is experimental.
   */
  syntax?: "auto" | "jsx" | "tsrx";
  generate?: "dom" | "ssr" | "universal" | "dynamic";
  hydratable?: boolean;
  dev?: boolean;
  /**
   * Names as written in source, carried into output so the dev and observe
   * runtimes can label the reactive graph after minification.
   * `components`: the tag as a third `createComponent` argument
   * (`createComponent(Home, props, "Home")`) — DOM and SSR output (SSR
   * keeps the `createComponent` call it would otherwise inline to
   * `Comp(props)`); not universal or dynamic. `bindings`: every compiled
   * binding effect named by what it writes — `span.textContent`,
   * `div.class:active`, a hole `div.children`, a spread `div.spread` — as
   * an options argument on `effect`/`insert`/`spread`; DOM output only.
   * `locations`: the source position (`src/App.tsx:12:5`, `filename`
   * relative to `root`) beside each emitted name — a fourth `createComponent`
   * argument, `loc` after `name` in a binding's options — so a console
   * report can point at the line; nothing without a `filename`.
   * The production runtimes ignore the names. Defaults to `dev`: unset,
   * every kind is on in dev and off otherwise; `true`/`false` sets every
   * kind; an object picks, and each kind it leaves unspecified follows
   * `dev`. Primitive names (`createSignal(0, { name: "count" })`) are not a
   * kind here — they come from the standalone `transformSourceNames` pass,
   * which the build tool runs on every module independently of this
   * transform.
   */
  sourceNames?: boolean | SourceNamesOptions;
  sourceMap?: boolean;
  contextToCustomElements?: boolean;
  delegateEvents?: boolean;
  delegatedEvents?: string[];
  omitQuotes?: boolean;
  omitAttributeSpacing?: boolean;
  inlineStyles?: boolean;
  effectWrapper?: "effect" | false;
  wrapConditionals?: boolean;
  memoWrapper?: "memo" | false;
  staticMarker?: string;
  validate?: boolean;
  omitNestedClosingTags?: boolean;
  omitLastClosingTag?: boolean;
  /** @deprecated Ignored. Binding slots, the only thing it compiled for, are removed. */
  serverComponents?: boolean;
  /** SSR-only, default `true`: component props literals with getters compile to module-level constructors with shared getters (#3511). */
  hoistProps?: boolean;
  /** Default `["For", "Show", "Switch", "Match", "Loading", "Reveal", "Portal", "Repeat", "Dynamic", "Errored"]`. */
  builtIns?: string[];
  requireImportSource?: false | string;
  renderers?: RendererOption[];
  /**
   * The directive the server-function pass (`transformDirectives`) extracts on this module,
   * default `"use server"`; `false` where no server-function pass runs on it (server functions
   * off, or their filter leaves the module out). The lint rules read it:
   * `solid/no-invalid-server-capture` reports the captures of that directive's functions, and
   * nothing with `false` (the functions stay where they are written).
   */
  serverDirective?: false | string;
  /**
   * Whether TypeScript checks this module when it is JavaScript (`.js`, `.jsx`, `.mjs`, `.cjs`)
   * with no `// @ts-check` or `// @ts-nocheck`, as the host knows the TypeScript programs that
   * hold it (`checksJs(path)` answers it): `true` checked, `false` in no checking program.
   * Left out (or `null`): unknown, where the lint rules that report only what TypeScript
   * accepts stay silent as in a checked file. The Vite plugin passes it.
   */
  checkJs?: boolean | null;
  /**
   * What the host knows of the project beyond this compile, for the lint rules (the compile's
   * own `generate`, `hydratable`, `dev` and `serverDirective` are filled in over it): whether
   * any server render exists, the server runtime, whether the server may run with DOM globals
   * something installs (`serverInstallsDom`: `false` is the project's attestation that the
   * server runtime defines no `document` and no shim, preload, adapter or polyfill installs
   * one, #291; left out, unknown, and
   * `solid/no-browser-globals-in-server-function` is silent), and the bundler's aliases in order: every
   * entry of the bundler's list (the checker reads which specifiers a RegExp `find` can match
   * off its source and flags). `{ opaque: true }`, or an entry with a `customResolver`, is one
   * the host cannot describe: no import is then proven Solid's. `{ opaque: true, solidAsk: true }`
   * is one the host can ask its own resolver about (the Vite plugin: another plugin's
   * `resolveId`), read as keeping Solid's packages in place: when a check whose outcome rests
   * on that reports something, the result's `identityRead` (not enumerable) is `true`, those
   * checks' errors fail nothing (other checks' errors fail as without the entry), and the host
   * keeps the result only if its resolver agrees (else it compiles again with `{ opaque: true }`).
   * Left out: no bundler is known,
   * and `solid-js`, `@solidjs/signals` and `@solidjs/web` are Solid 2's by premise.
   */
  render?: {
    serverRender?: boolean;
    serverRuntime?: string;
    serverInstallsDom?: boolean;
    /**
     * Whether the browser the pages render in checks spelling (`solid-check.json`'s
     * `render.spellChecker`): `false` where it checks none, and
     * `solid/no-boolean-enumerated-attribute` leaves `spellcheck={false}` alone. Left out:
     * unknown. `projectRoot`'s manifests make it `false` for a VS Code extension, whatever
     * this says.
     */
    spellChecker?: boolean;
    aliases?: (
      | { find: string | RegExp; replacement: string; customResolver?: unknown }
      | { opaque: true; solidAsk?: boolean }
    )[];
  };
  /**
   * The project's root, whose own files the lint rules read as `solid-check` and the language
   * server read their root's (one reader, so the hosts answer alike), each read once per root
   * and kept until `invalidateProjectFacts()`: the `package.json` files at and above it (a VS
   * Code extension's pages check no spelling: `render.spellChecker` `false`) and under it
   * (`.gitignore` respected, `node_modules` skipped: a module whose nearest package names
   * React's or Preact's runtime and none of Solid's is compiled by that runtime, found by
   * `filename`), and the program under it (its modules, stylesheets, pages, images and style
   * tools' files: whether the style picture is known, whether the builds render the same tree).
   * Left out: none is read, as in a host without a root (never the working directory), and a
   * rule whose report one of these facts could silence is silent. Resolved against the working
   * directory.
   */
  projectRoot?: string;
  /**
   * Passes to run before the JSX transform, on the same parse and print:
   * what `transformSourceNames`, `transformLazy` and then `transformRefresh`
   * would have done to the module, with this call's `filename` and `sourceMap`. One call instead of
   * three; the map is against the source. Dev locations, error positions and
   * refresh `location`s are positions in the source, refresh signatures hash
   * the components as written.
   */
  passes?: TransformPasses;
  /**
   * Lint rules to run on this compile's own analysis (no extra parse): `true` runs every rule
   * `solid/v2-strict` turns on, as a warning; otherwise eslint-plugin-solid's configuration: a
   * preset (`"solid/v2-strict"`), an array of presets (a later one wins), `{ extends, rules }`
   * (no `extends`: `solid/v2-strict`), or an object of rule levels, which runs only the rules
   * it turns on. An `"error"` fails the compile. Their diagnostics join `diagnostics`, with a
   * `solid/configuration` warning for each option no rule reads; the output is the same with or
   * without them. Not run on TSRX sources or on modules `requireImportSource` skips.
   */
  checks?: boolean | ChecksConfig;
}

export interface TransformPasses {
  /**
   * The reactive-primitive naming pass (`transformSourceNames`), first. `root`
   * comes from `transform`'s own option; `locations` defaults to `true`.
   */
  sourceNames?: boolean | Pick<TransformSourceNamesOptions, "locations">;
  /** The `lazy()` module-URL pass (nothing without a `filename`). */
  lazy?: boolean;
  /** The solid-refresh pass, with `transformRefresh`'s options. */
  refresh?:
    | boolean
    | Pick<TransformRefreshOptions, "bundler" | "fixRender" | "granular" | "importSource">;
}

export interface RendererOption {
  name: string;
  moduleName?: string;
  elements: string[];
}

export interface TransformResult {
  code: string;
  map?: string | null;
  /** Extracted scoped CSS for TSRX sources. */
  css?: string | null;
  /** Space-separated TSRX scope hashes. */
  cssHash?: string | null;
  /** Warnings the compile reported; absent when there are none. */
  diagnostics?: Diagnostic[];
}

/** A replacement of the source between two offsets (an insertion when they are equal). */
export interface TextEdit {
  /** Authored JavaScript string offset in UTF-16 code units. */
  start: number;
  /** Authored JavaScript string offset in UTF-16 code units. */
  end: number;
  replacement: string;
}

/** One fix for a diagnostic: its edits, applied together, make the code compile without it. */
export interface Suggestion {
  message: string;
  /** Non-overlapping, in source order. */
  edits: TextEdit[];
}

/** A compile error or warning. */
export interface Diagnostic {
  /** Stable code, such as `solid/parse` or `solid/ref-optional-target`. */
  code: string;
  severity: "error" | "warning";
  message: string;
  /** Authored JavaScript string offset in UTF-16 code units. */
  start: number;
  /** Authored JavaScript string offset in UTF-16 code units. */
  end: number;
  /** 1-based line of `start`. */
  line: number;
  /** 0-based column of `start`, in UTF-16 code units. */
  column: number;
  /** Fixes, each a complete alternative; empty where no edit is known to be correct. */
  suggestions: Suggestion[];
}

/**
 * What `transform` and `transformAsync` throw for a compile error: the message, the error's
 * `code`, and its `diagnostics` (the error first).
 */
export interface CompileError extends Error {
  code?: string;
  diagnostics: Diagnostic[];
}

export function transform(code: string, options?: TransformOptions | null): TransformResult;
export function transformAsync(
  code: string,
  options?: TransformOptions | null
): Promise<TransformResult>;

/**
 * The Vite dev server's project store (ARCHITECTURE.md D10): the modules a dev server
 * transforms, each recorded from its own compile (one parse for both), with the cross-module
 * rules (`solid/no-accessor-as-prop`) over the resolution the host hands it. Experimental.
 */
export interface DevProject {
  /**
   * `transformAsync`, recording the module at `path` in the store from the compile's session.
   * `store`: `"observed"` (recorded from the compile), `"loaded"` (the store parsed it itself),
   * `"current"` (it held that text), `"none"` (no `path`).
   */
  transformAsync(
    code: string,
    options: TransformOptions | null | undefined,
    path: string | null | undefined
  ): Promise<TransformResult & { readonly store: "observed" | "loaded" | "current" | "none" }>;
  /** The store's own load of a file no compile records; whether its text changed. */
  updateAsync(path: string, text: string): Promise<boolean>;
  /** Whether the store holds `path` (with `text`, when given). */
  holds(path: string, text?: string | null): boolean;
  /** Removes a deleted file; its importers are rechecked. */
  remove(path: string): boolean;
  /** Forgets every resolution (a file was added or deleted). */
  resolveAll(): void;
  /** The host's answers for `drain().resolve`: `[importer, specifier, kind, id]`. */
  answer(answers: [string, string, "file" | "external" | "unresolved", string][]): void;
  /** Modules `drain().load` listed that the host could not load: unresolved until they exist. */
  unloadable(paths: string[]): void;
  /**
   * What the store needs (`resolve`: imports to resolve; `load`: modules to load) and the
   * files whose reported diagnostics changed since the last drain (listed once nothing is left
   * to resolve or load). `restsOn[i]`: the store paths whose Solid identity `diagnostics[i]`
   * rests on (the file's own first; for an imported signal, the module declaring it), which a
   * host whose bundler may redirect Solid's specifiers proves before reporting it.
   */
  drain(): {
    resolve: [importer: string, specifier: string][];
    load: string[];
    changed: { path: string; text?: string; diagnostics: Diagnostic[]; restsOn?: string[][] }[];
  };
  /** The text the store holds for `path`; `null` when it does not hold the file. */
  text(path: string): string | null;
  /**
   * The cross-module diagnostics of `path` now; `null` when the store does not hold it. Here
   * and in `drain`, a diagnostic carries only the fixes the CLI and the language server offer
   * (a `.tsrx` file's checked to load again as TSRX).
   */
  diagnostics(path: string): Diagnostic[] | null;
  /**
   * The kinds of `path`'s exports (D8 summaries, through re-exports), and whether every value
   * export is a component.
   */
  exports(path: string): { exports: Record<string, string>; components: boolean } | null;
  /** The store's size and work; `fixLoads`: `.tsrx` fixes checked by loading their edited text. */
  stats(): { files: number; observed: number; loaded: number; fixLoads: number; storeMs: number };
}

/**
 * A dev project store with these cross-module rules; `null` without the native binding's.
 * `serverDirective`: the directive the project's server-function pass extracts (default
 * `"use server"`), as the compiles the store observes read it.
 */
export function createDevProject(
  rules?: Record<string, "off" | "warn" | "error">,
  options?: {
    serverDirective?: string;
    /**
     * The bundler's import aliases (`render.aliases`' form), without a plugin hook's entry:
     * read for Solid's identity alone. A cross-module report resting on a module they leave
     * unproven (an alias touching a Solid specifier, a `customResolver`) is not reported, as
     * the compiles' checks are silent there.
     */
    aliases?: NonNullable<TransformOptions["render"]>["aliases"];
    /**
     * The project's root, whose own files the store's checks read (`TransformOptions`'
     * `projectRoot`). Left out: none read.
     */
    projectRoot?: string;
  }
): DevProject | null;

/** A lint rule's id: `solid/<rule>` (see `checkRules()`). */
export type CheckRuleId =
  // rule-list:check-rule-ids begin: generated from the registry by `SOLID_UPDATE_RULE_LISTS=1 cargo test -p solid_project --test rule_lists`
  | "solid/components-return-once"
  | "solid/event-handlers"
  | "solid/imports"
  | "solid/jsx-no-script-url"
  | "solid/no-boolean-enumerated-attribute"
  | "solid/no-browser-globals-in-server-function"
  | "solid/no-destructure"
  | "solid/no-innerhtml"
  | "solid/no-invalid-server-capture"
  | "solid/no-module-scope-reactive-primitive"
  | "solid/no-react-specific-props"
  | "solid/no-restated-default-options"
  | "solid/no-single-arg-create-effect"
  | "solid/no-store-mutation-outside-setter"
  | "solid/no-unassigned-vars"
  | "solid/no-unused-signal"
  | "solid/no-write-in-pure-computation"
  | "solid/prefer-for"
  | "solid/prefer-structured-class"
  | "solid/reactivity"
  | "solid/removed-api"
  | "solid/require-async-server-function"
  | "solid/self-closing-comp"
  | "solid/style-prop"
  | "solid/valid-use-server"
  | "solid/validate-jsx-nesting"
  // rule-list:check-rule-ids end
  | (string & {});

/** A rule's level: `"off"`/`0`, `"warn"`/`1` (a warning) or `"error"`/`2`. */
export type CheckLevel = "off" | "warn" | "error" | 0 | 1 | 2;

/** Lint rules and their levels, alone or as eslint-plugin-solid's `[level, options]`. */
export type CheckRules = Partial<
  Record<CheckRuleId, CheckLevel | [CheckLevel] | [CheckLevel, Record<string, unknown>]>
>;

/** eslint-plugin-solid's presets. */
export type CheckPreset = "solid/recommended" | "solid/typescript" | "solid/v2" | "solid/v2-strict";

/**
 * A lint rule configuration, eslint-plugin-solid's: a preset, presets (a later one wins),
 * `{ extends, rules }` (`rules` over the presets; no `extends`: `solid/v2-strict`), or an object
 * of rule levels alone (only the rules it turns on run). A plugin rule the compiler does not
 * implement is accepted and ignored.
 */
export type ChecksConfig =
  | CheckPreset
  | CheckPreset[]
  | { extends?: CheckPreset | CheckPreset[]; rules?: CheckRules }
  | CheckRules;

/**
 * `check`'s options: `transform`'s (its `passes` and `checks` ignored; printing options change
 * nothing), and `rules`.
 */
export interface CheckOptions extends Omit<TransformOptions, "passes" | "checks"> {
  /** The rules to run; `solid/v2-strict` when absent. An unknown preset, rule or level throws. */
  rules?: ChecksConfig;
}

/**
 * Lints a module on the compiler's own analysis (parse, facts and render plans as `transform`
 * computes them; no emit): the analysis's warnings, then the rules' diagnostics in source
 * order, each with its rule id as `code` and fixes where one is known to be safe. Throws a
 * `CompileError` where `transform` would.
 */
export function check(code: string, options?: CheckOptions | null): Diagnostic[];

/**
 * Whether TypeScript checks the JavaScript file at `path` with no pragma: `true` when a program
 * with `checkJs` includes it (the `tsconfig.json` or `jsconfig.json` that includes it, through
 * its `extends`, `allowJs` defaulting to `checkJs`, or any config of the workspace) and no
 * config sets `noCheck`; `false` when no JSON file of the workspace's repository
 * (`setConfigRoots`), whatever its name, sets `checkJs` and the search was complete (a
 * repository root with no workspace above it); `null` otherwise: a checking program's imports
 * may reach the file, no workspace was given, or it is not JavaScript. The configs read are
 * kept until `invalidateConfigs`. `null` with a binding that predates it.
 */
export function checksJs(path: string): boolean | null;

/**
 * The directories whose repository's configs (every JSON file there, every `tsconfig*` and
 * `jsconfig*` file of any extension, the configs of their ancestors, and what their `extends`,
 * `references` and `package.json` scripts' `tsc -p` reach) are the workspace's TypeScript
 * programs, for `checksJs`. `observed`: for a live host (a dev server), the directories whose
 * file events it passes to `invalidateConfigs`; `false` is then answered only when the search
 * lies under them, and what was read outside them is compared for edits at most once per
 * 250 ms (off the asking thread while questions keep coming). A watching build passes `[]`.
 */
export function setConfigRoots(roots: string[], observed?: string[] | null): void;

/**
 * Reads the workspace's configs (`setConfigRoots`) on a thread of their own, for a host that
 * will ask `checksJs` soon (a dev server or build with lint rules, at its start): the first
 * question then waits only for what is left of the read. The answers are the same. Nothing
 * with a binding that predates it.
 */
export function prefetchConfigs(): void;

/**
 * Files or directories changed on disk (created, edited, removed, moved): one that can change
 * what the configs say makes `checksJs` read every config again, and the answer is `true`. Such
 * a path is a config or a file one extends, a file of any name the search reads (`*.json`,
 * `*.jsonc`, `tsconfig*`) that names an option, a workspace marker, an ignore file, a
 * `CACHEDIR.TAG`, or a directory moved in or out that holds one. A JSON write that says
 * nothing (a build's output) answers `false` and changes nothing.
 */
export function invalidateConfigs(paths: string[]): boolean;

/**
 * Drops the facts read for every `projectRoot` (its manifests, stylesheets, pages and modules):
 * the next compile or dev project that names one reads them again. A no-op with a binding that
 * predates it.
 */
export function invalidateProjectFacts(): void;

/**
 * A file event at `file` (`createdOrRemoved`: created, removed or renamed): drops the facts of
 * each root it may move (a `package.json`, a stylesheet, a page, an image or a style tool's file
 * under the root, a module created or removed or whose scan moved, a `package.json` above it).
 * Whether any was dropped. A dev server calls it on every file event.
 */
export function projectFileChanged(file: string, createdOrRemoved?: boolean): boolean;

/** The lint rules `check` and `transform`'s `checks` know, in id order. */
export function checkRules(): { id: string; description: string }[];

/**
 * A lint rule configuration resolved: the levels of the rules it turns on (`true`:
 * `solid/v2-strict`'s rules as warnings) and its warnings (options no rule reads). `rules` has
 * every rule; `compileRules` the single-file ones (what `transform`'s `checks` runs) and
 * `projectRules` the cross-module ones (what `createDevProject` runs). Throws on an unknown
 * preset, rule or level; `null` with a binding that predates it.
 */
export function resolveChecks(config: true | ChecksConfig): {
  rules: Record<string, "warn" | "error">;
  compileRules: Record<string, "warn" | "error">;
  projectRules: Record<string, "warn" | "error">;
  warnings: string[];
} | null;

/**
 * `analyze`'s options: `transform`'s (its `passes` ignored: the facts describe the module as
 * written; printing options change nothing), and `refresh`.
 */
export interface AnalyzeOptions extends Omit<TransformOptions, "passes" | "checks"> {
  /** Also report the refresh pass's components, signatures and dependencies. Default `false`. */
  refresh?: boolean;
  /** Also report the functions shaped like components, the lint rules' set (facts 1.1). Default `false`. */
  componentShapes?: boolean;
}

/** How the compiled code evaluates an expression. */
export type Evaluation =
  /** Folded at compile time into the markup or the call: never evaluated at runtime. */
  | "static"
  /** Evaluated once, untracked. */
  | "once"
  /** Re-evaluated in a render effect (an attribute write, an inserted child, a spread). */
  | "effect"
  /** Passed as a getter (a component prop, children, a spread prop): tracked where it is read. */
  | "getter"
  /** Behind a memo (a fragment's child, a lowered `<Show>`'s condition). */
  | "memo"
  /** An event handler: called on events, never tracked. */
  | "handler"
  /** A ref, applied once. */
  | "ref";

/**
 * One sub-expression that makes an expression reactive. The rule is syntactic: every call may
 * read a signal (`count()`), every member access a prop or a store path (`props.user.name`). A
 * chain is one read; a call's arguments are reads of their own. Nothing inside a function or a
 * nested JSX element is a read; a member of an `import * as ns` namespace is not one.
 */
export interface FactsRead {
  start: number;
  end: number;
  kind: "call" | "member" | "tagged-template" | "import" | "spread" | "in";
  /** The identifier the chain starts at (`count`, `props`, `this`), when it starts at one. */
  root: string | null;
}

/** One expression a JSX element, component or fragment holds. */
export interface ExpressionFact {
  start: number;
  end: number;
  /** `attribute` (an attribute's or a prop's value), `child`, `spread`, `event` (a handler or its bound data), `ref`. */
  role: "attribute" | "child" | "spread" | "event" | "ref";
  /** The attribute, prop or event name as written, for `attribute` and `event`. */
  name: string | null;
  /** Index in `Facts.elements` of the element, component or fragment that holds it. */
  element: number;
  /** It reads something that can change (`reads` says what), the static marker aside. */
  reactive: boolean;
  /** A static-marker comment (`/*@static*\/`) precedes it. */
  marked: boolean;
  /** It is JSX or holds JSX. */
  hasJsx: boolean;
  evaluation: Evaluation;
  /** `evaluation` re-reads it when what it reads changes (`effect`, `getter`, `memo`). */
  tracked: boolean;
  /** What it folds to at compile time (non-finite numbers are `null`). */
  value: string | number | boolean | null;
  reads: FactsRead[];
}

/** What the render plan decided for an element (a component's props count as attributes). */
export interface ElementPlan {
  layout: "template" | "universal" | "component" | "fragment" | "lowered";
  staticAttributes: number;
  onceAttributes: number;
  trackedAttributes: number;
  events: number;
  refs: number;
  spreads: number;
  /** Text, and child expressions folded into the markup. */
  staticChildren: number;
  /** Child expressions inserted at runtime ("holes"). */
  childExpressions: number;
  /** Of `childExpressions`, the ones re-read reactively. */
  trackedChildren: number;
}

/** One JSX element or fragment. */
export interface ElementFact {
  start: number;
  end: number;
  /** The tag as written; `""` for a fragment. */
  tag: string;
  tagStart: number | null;
  tagEnd: number | null;
  kind: "native" | "component" | "built-in" | "fragment";
  /** A component tag spelled like a built-in that names a binding, so the built-in is not imported. */
  shadowsBuiltIn: boolean;
  /** A JSX root: not inside another element's markup. */
  root: boolean;
  /** Index in `Facts.elements` of the innermost element holding it. */
  parent: number | null;
  plan: ElementPlan;
}

/** An identifier the transform evaluates in a JSX expression. */
export interface IdentifierFact {
  start: number;
  end: number;
  name: string;
  /** It sees a declaration initialized there (otherwise nothing is known: a global, a parameter). */
  declared: boolean;
  /** `const` or an import. */
  constant: boolean;
  /** A function declaration, or a binding initialized with a function. */
  function: boolean;
  /** The string, number or boolean the binding is known to hold there. */
  value: string | number | boolean | null;
}

/** A component the refresh pass registers (`refresh: true`). */
export interface ComponentFact {
  start: number;
  end: number;
  name: string;
  declaration: "function" | "declarator" | "context";
  /** The hot-reload signature as hex, `"after-render-fix"` when only the pass can compute it, or `null`. */
  signature: string | null;
  /** Module-scope and global names it reads, in first-seen order. */
  dependencies: string[];
}

/**
 * A function shaped like a component (facts 1.1): what the lint rules treat as one
 * (eslint-plugin-solid's rule: it holds JSX of its own and is not lowercase-named, a render
 * prop, a callback of a non-PascalCase call, an IIFE, a method or a class field's value).
 * Not the refresh pass's `components` (neither holds the other). With `componentShapes: true`.
 */
export interface ComponentShape {
  start: number;
  end: number;
}

/**
 * The compiler's facts about one module. Offsets are UTF-16 code units of the source; every
 * table is sorted by `start` (outer before inner at equal starts).
 *
 * `version` is `major.minor`: within a major the facts only grow (new tables, fields or values,
 * each bumping the minor); a removal or a change of meaning bumps the major. A string field may
 * gain new values within a major: handle unknown ones.
 */
export interface Facts {
  version: string;
  /** `requireImportSource` skips the module: every table is empty. */
  skipped: boolean;
  expressions: ExpressionFact[];
  elements: ElementFact[];
  identifiers: IdentifierFact[];
  /** With `refresh: true`; empty otherwise. */
  components: ComponentFact[];
  /** With `refresh: true`: how the refresh pass treats the module; `null` otherwise. */
  refresh: "skip" | "reload" | "register" | null;
  /** With `componentShapes: true` (1.1); empty otherwise. */
  componentShapes: ComponentShape[];
  /** Warnings the analysis reported. */
  diagnostics: Diagnostic[];
}

/**
 * The compiler's own facts about a module (parse and analysis, no emit): which JSX expressions
 * are reactive and how the compiled code evaluates them, which tags are native elements,
 * components or built-ins, compile-time values, and with `refresh` the components' hot-reload
 * signatures. Throws a `CompileError` where `transform` would.
 */
export function analyze(code: string, options?: AnalyzeOptions | null): Facts;

/**
 * The process's analysis cache, off by default: with `SOLID_COMPILER_CACHE=1` in the environment
 * (read on the first compile), `transform` and `transformAsync` share one module's facts and
 * render plans between compiles whose analysis inputs are equal (the client and SSR compiles of
 * a module, or the same text compiled again). Output is the same hit or miss.
 * `SOLID_COMPILER_CACHE_MB` bounds its estimated size (64 by default).
 */
export interface AnalysisCacheStats {
  hits: number;
  misses: number;
  evictions: number;
  entries: number;
  /** The estimated size of the analyses held. */
  bytes: number;
}

/** The analysis cache's counters since the process started or `clearAnalysisCache()`; `null` when it is off. */
export function analysisCacheStats(): AnalysisCacheStats | null;
/** Empties the analysis cache and zeroes its counters. */
export function clearAnalysisCache(): void;

export interface ProjectTsrxForTypecheckOptions {
  filename?: string;
}

export interface TsrxTypecheckEmbeddedRegion {
  kind: "css" | "script";
  /** Authored JavaScript string offset in UTF-16 code units. */
  start: number;
  /** Authored JavaScript string offset in UTF-16 code units. */
  end: number;
  content: string;
}

export interface TsrxTypecheckMapping {
  /** Authored JavaScript string offset in UTF-16 code units. */
  sourceStart: number;
  /** Generated JavaScript string offset in UTF-16 code units. */
  generatedStart: number;
  sourceLength: number;
  generatedLength: number;
}

export interface TsrxTypecheckProjectionResult {
  /** Valid post-semantic-rewrite TypeScript/TSX. */
  code: string;
  /** JSON source map from virtual TSX back to the authored `.tsrx` source. */
  map: string;
  /** Exact equal-text ranges suitable for editor feature mappings. */
  mappings: TsrxTypecheckMapping[];
  css: string;
  cssHash: string | null;
  embeddedRegions: TsrxTypecheckEmbeddedRegion[];
  /**
   * The compile's error (the message `transform` throws) when the compiler rejects the module:
   * the projection is then that of the parser's editor recovery, so an editor keeps the
   * module's types. `null` for a module the compiler accepts. A rejected module whose recovery
   * does not project to valid TSX throws the error instead.
   */
  error: string | null;
}

/**
 * Experimental compiler-owned TSRX projection for typechecking and editor
 * tooling. This API is host-independent and does not run a runtime renderer.
 */
export function projectTsrxForTypecheck(
  code: string,
  options?: ProjectTsrxForTypecheckOptions | null
): TsrxTypecheckProjectionResult;

export interface DirectiveImportDefinition {
  kind?: "named" | "default";
  name?: string;
  source: string;
}

/**
 * Options for the experimental `"use server"` directive pass. Applies to
 * plain `.js`/`.ts` modules as well as JSX/TSX.
 */
export interface TransformDirectivesOptions {
  /** Required — function IDs hash the root-relative file path. */
  filename: string;
  /** Project root for ID hashing. Defaults to the working directory. */
  root?: string;
  /**
   * `"server"` keeps the module and registers extracted functions;
   * `"client"` replaces them with reference proxies and strips server-only
   * code.
   */
  mode: "server" | "client";
  /** `"development"` appends function names to generated IDs. */
  env?: "production" | "development";
  /** @default "use server" */
  directive?: string;
  sourceMap?: boolean;
  /** Runtime import for `registerServerReference` (server output). */
  register?: DirectiveImportDefinition;
  /** Runtime import for `createServerReference` (both outputs). */
  create?: DirectiveImportDefinition;
}

/** One extracted server function, for building a bundler manifest. */
export interface ServerFunctionMeta {
  /** The wire ID (`<name>-<hash>[-<ordinal>]`). */
  id: string;
  /**
   * The dotted binding path that names the function, such as
   * `handlers.save`. `anonymous` when no enclosing binding applies.
   */
  name: string;
  /** Export names bound to this function (module-level directives only). */
  exports: string[];
}

export interface TransformDirectivesResult {
  code: string;
  map?: string | null;
  /** False when the module contained no matching directive. */
  valid: boolean;
  functions: ServerFunctionMeta[];
}

export function transformDirectives(
  code: string,
  options: TransformDirectivesOptions
): TransformDirectivesResult;
/** `transformDirectives` on the libuv thread pool (a native async task): its result, or its error as a rejection. */
export function transformDirectivesAsync(
  code: string,
  options: TransformDirectivesOptions
): Promise<TransformDirectivesResult>;

/**
 * Options for the experimental `lazy()` module-URL pass (ported from
 * vite-plugin-solid's `lazy-module-url` Babel plugin).
 */
export interface TransformLazyOptions {
  /**
   * Mirrors the Babel plugin: without a filename the pass is a no-op (the
   * emitted placeholder is only useful to a bundler resolving relative to a
   * module id).
   */
  filename?: string;
  sourceMap?: boolean;
}

export function transformLazy(code: string, options?: TransformLazyOptions | null): TransformResult;
/** `transformLazy` on the libuv thread pool (a native async task): its result, or its error as a rejection. */
export function transformLazyAsync(
  code: string,
  options?: TransformLazyOptions | null
): Promise<TransformResult>;

/**
 * Options for the experimental solid-refresh HMR pass (ported from the
 * `solid-refresh` Babel plugin, `jsx: false` mode). Dev-only.
 */
export interface TransformRefreshOptions {
  /**
   * Used for `location` metadata (relative to `root`) and to pick the parser
   * dialect. Without it no locations are emitted.
   */
  filename?: string;
  /**
   * Project root the `location` paths are made relative to. Defaults to the
   * working directory, matching the Babel plugin.
   */
  root?: string;
  /**
   * Selects the HMR API — the runtime modes `solid-js/refresh` knows:
   * `import.meta.hot` (vite), or `module.hot` / `import.meta.webpackHot`
   * (standard: webpack, Rspack — the runtime probes for whichever exists).
   * @default "standard"
   */
  bundler?: "vite" | "standard";
  /**
   * Wrap top-level `render()`/`hydrate()` calls (imported from
   * `@solidjs/web`) with `hot.dispose` cleanup.
   * @default true
   */
  fixRender?: boolean;
  /**
   * Emit per-component `signature`/`dependencies` metadata for granular HMR.
   * @default true
   */
  granular?: boolean;
  /**
   * The Babel plugin's JSX-granularity mode is not ported; only `false` is
   * accepted (what vite-plugin-solid passes).
   */
  jsx?: false;
  /**
   * Module the runtime helpers (`$$registry`, `$$component`, `$$refresh`,
   * `$$decline`) are imported from. The dev-only `solid-js/refresh` entry
   * exposes the same frozen ABI.
   * @default "solid-refresh"
   */
  importSource?: string;
  sourceMap?: boolean;
}

export function transformRefresh(
  code: string,
  options?: TransformRefreshOptions | null
): TransformResult;
/** `transformRefresh` on the libuv thread pool (a native async task): its result, or its error as a rejection. */
export function transformRefreshAsync(
  code: string,
  options?: TransformRefreshOptions | null
): Promise<TransformResult>;

/**
 * Options for the `sourceNames.primitives` pass: reactive primitives named
 * after the identifier they are declared as. `const [count, setCount] =
 * createSignal(0)` becomes `createSignal(0, { name: "count" })`; inside a
 * non-component function the name is prefixed with that function's
 * (`createCounter.count`). Only calls resolving to imports from `solid-js` /
 * `@solidjs/signals` are named, and an explicit `name` is never overridden.
 * Plain JavaScript in and out, so it applies to `.ts`/`.js` modules too.
 * This standalone pass is the single owner of primitive naming: the build
 * tool (`@solidjs/vite-plugin`) runs it on every module — `.ts`, `.js` and
 * JSX files alike — independently of which JSX compiler (this one or
 * `@solidjs/babel-plugin`) handles the file's JSX. `transform()`'s
 * `sourceNames` option covers only the JSX-level kinds.
 */
export interface TransformSourceNamesOptions {
  /**
   * Picks the parser dialect (`.ts`, `.tsx`, `.js`, `.jsx`); TSX without
   * one. Also the file the `loc` strings name: without one no `loc` is
   * written.
   */
  filename?: string;
  /**
   * Write `loc` after `name` in each options literal: the call's
   * `file:line:col` (`filename` relative to `root`, column 1-based), so
   * `createSignal(0, { name: "count", loc: "src/store.ts:3:22" })`. An
   * explicit `name` is kept and `loc` still added; an explicit `loc` is
   * never overridden. The pass only runs for the dev and observe postures,
   * so this is on by default.
   * @default true
   */
  locations?: boolean;
  /**
   * Project root the `loc` paths are made relative to. Defaults to the
   * working directory.
   */
  root?: string;
  sourceMap?: boolean;
}

export function transformSourceNames(
  code: string,
  options?: TransformSourceNamesOptions | null
): TransformResult;
/** `transformSourceNames` on the libuv thread pool (a native async task): its result, or its error as a rejection. */
export function transformSourceNamesAsync(
  code: string,
  options?: TransformSourceNamesOptions | null
): Promise<TransformResult>;
