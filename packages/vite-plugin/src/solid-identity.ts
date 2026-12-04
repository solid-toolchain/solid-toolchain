// Solid's identity under a plugin's `resolveId` hook (#86), proven by Vite's own resolver.
//
// The lint rules that read Solid's identity (`createSignal` imported from `solid-js` is Solid's
// `createSignal`) hold only while the bundler sends Solid's specifiers to Solid's installed
// packages. `renderOption` forwards Vite's `resolve.alias` for the checker to read, and one
// `{ opaque: true }` last when another plugin has a `resolveId` hook (`vite-tsconfig-paths`,
// SolidStart/vinxi, Vitest): the checker cannot read a hook, so every identity is unproven and
// those rules are silent (`Unproven::OpaqueAlias`). That entry is in most real projects.
//
// A hook is code, but Vite can run it: `this.resolve` asks the whole pipeline (every plugin's
// `resolveId`, `resolve.alias`, Vite's own resolver) what an import resolves to, with the hook
// in place. The entry goes as `{ opaque: true, solidAsk: true }` (`Alias::OpaqueSolidAsk`): the
// checks read it as keeping Solid's packages in place, in their one run, and the compile keeps
// the diagnostics of the checks whose outcome rests on that apart (no error of theirs fails it)
// and says whether there are any (`identityRead`). Only for such a module does the plugin ask
// (`withSolidIdentity` in `index.ts`): `kept` answers for that module, in the environment that
// compiles it, and a no compiles it again with the entry opaque. It is yes when:
//
// - Every Solid specifier the module may load (`solid-js`, `@solidjs/signals`,
//   `@solidjs/web`), from this module as importer, resolves to that package's installed copy:
//   a file under `node_modules/<name>/`, real path, whose manifest there names the package
//   and a Solid 2 version. Asked as Vite resolves the module's own imports: from its full id,
//   query included (`a.tsx?worker_file&type=module` is a module of its own, and a hook may
//   answer by the query), in the environment compiling it (`resolve.conditions` and hooks
//   keyed on `ssr` differ), with no options in dev (import analysis passes none) and in a
//   build each `kind` rolldown may pass for the module's imports of it (`import-statement`,
//   and `dynamic-import` or `require-call` when its text may hold one). One answer per
//   (environment, specifier, kind, module id), nothing shared between modules: a hook may
//   answer per file (`vite-tsconfig-paths` picks a solution-style tsconfig's project by its
//   `include`/`exclude`, per file; Vite's own resolver reads tsconfig `paths` too, with
//   `resolve.tsconfigPaths`). Where an answer lands is read from the resolved id alone, once. A specifier the module does not name is not asked, except `@solidjs/web` in a JSX
//   module (the transform's output imports it). An optimized dependency (dev client:
//   `node_modules/.vite/deps/…`) stands for its source entry only when the optimizer's own
//   bundle can take no plugin of the project's: Vite bundles it with `resolve.alias` and its
//   own resolver alone (`createBackCompatIdResolver`), so only an `optimizeDeps` plugin of
//   the project's own may redirect inside it.
// - Every import inside Solid's packages, from those entries on, transitively (relative ones,
//   and Solid's specifiers and their subpaths: `@solidjs/web` imports `solid-js/internal`,
//   `solid-js` imports `@solidjs/signals`), resolves through the same pipeline into the
//   package it names (a relative one: the package it is written in). Asked once per
//   environment and entry. Imports of other packages (`seroval`) are not Solid's identity and
//   are not walked; nor is a dynamic import of a computed URL (`@solidjs/web`'s
//   `import(entryUrl)`): no `resolveId` hook sees one, the runtime loads the URL as computed.
// - The module does not run under Vitest. `vi.mock('solid-js')` replaces the module in the
//   runner, after resolution and for every module the test loads (not only the test file):
//   no answer of the resolver proves what such a module imports. So under Vitest the hook's
//   entry stays opaque for every module.
//
// Anything else (a resolution to a wrapper or a copy elsewhere, a virtual module, a failed or
// external resolution in the client, a parse that fails) keeps the entry opaque: the rules
// stay silent, as before. Only the hook's entry is lifted: a `resolve.alias` entry that touches
// Solid, or a `customResolver`, is read by the checker as before. What was asked is kept for the
// plugin's life (a config change restarts it) until `forget`: a manifest, a tsconfig or a
// lockfile changed; a module's own answers also go when it is deleted (`drop`). That includes
// a no from a resolve that failed (an optimizer re-run, a file the hook reads appearing
// later): sticky until then, which only drops reports.

import { readFileSync, realpathSync, statSync } from 'fs';
import path from 'path';
import { parseAst, parseSync } from 'vite';

/** Solid 2's packages, whose identity the rules read (`Redirected::SPECIFIERS`). */
export const SOLID_PACKAGES = ['solid-js', '@solidjs/signals', '@solidjs/web'] as const;

/** What `this.resolve` answers: Rollup's `ResolvedId`, or nothing. */
type Resolved = { id: string; external?: boolean | 'absolute' | 'relative' } | null | undefined;
/** `this.resolve` of the environment compiling the module, with the options Vite's own import
 * resolution passes for an import of that `kind` (see the module documentation). */
type Resolve = (specifier: string, importer: string, kind: ImportKind) => Promise<Resolved>;

/** What the checks read of the environment that compiles the module. */
export interface IdentityEnvironment {
  name: string;
  config?: {
    consumer?: string;
    command?: string;
    root?: string;
    build?: { outDir?: string };
    resolve?: { dedupe?: readonly string[] };
    optimizeDeps?: {
      rolldownOptions?: { plugins?: unknown };
      esbuildOptions?: { plugins?: unknown };
    };
  };
  depsOptimizer?: {
    isOptimizedDepFile(id: string): boolean;
    metadata: {
      optimized: Record<string, { file: string; src?: string }>;
      discovered: Record<string, { file: string; src?: string }>;
    };
  };
}

/** The most files of Solid's packages one walk reads before it gives up (unproven). */
const MAX_FILES = 400;

/** The package `specifier` names, when it is Solid's (`solid-js/internal` is `solid-js`'s). */
export function solidPackageOf(specifier: string): string | undefined {
  return SOLID_PACKAGES.find((name) => specifier === name || specifier.startsWith(name + '/'));
}

/**
 * The Solid package `file` (a real path) is a file of, as installed: under
 * `node_modules/<name>/` with no `node_modules` below it (a nested dependency is another
 * package), as the CLI's resolver reads it (`installed_as`).
 */
export function installedSolidPackage(file: string): { name: string; dir: string } | undefined {
  const posix = file.split(path.sep).join('/');
  const at = posix.lastIndexOf('/node_modules/');
  if (at < 0) return undefined;
  const rest = posix.slice(at + '/node_modules/'.length);
  const name = SOLID_PACKAGES.find((name) => rest.startsWith(name + '/'));
  if (!name) return undefined;
  return { name, dir: posix.slice(0, at + '/node_modules/'.length + name.length) };
}

export class SolidIdentity {
  /** Where each Solid specifier resolves, by environment, specifier, kind and module id. */
  private entries = new Map<string, Promise<string | boolean>>();
  /** The keys of `entries` asked from each module, by its file (`drop`). */
  private entriesOf = new Map<string, Set<string>>();
  /** The verdict of each walk, by environment and entry file. */
  private walks = new Map<string, Promise<boolean>>();
  /** Whether each package directory's manifest is Solid 2's of that name. */
  private manifests = new Map<string, boolean>();
  /** The real path of each file a Solid specifier resolved to. */
  private realpaths = new Map<string, string | null>();
  /** Where each resolved id (by environment and package) loads Solid from (`located`). */
  private locations = new Map<string, string>();

  /**
   * @param underTestRunner The modules run under Vitest, whose `vi.mock` replaces modules after
   *   resolution: nothing is proven.
   */
  constructor(private readonly underTestRunner: boolean) {}

  /** Forgets every answer: a manifest, a tsconfig or a lockfile changed. */
  forget(): void {
    this.entries.clear();
    this.entriesOf.clear();
    this.walks.clear();
    this.manifests.clear();
    this.realpaths.clear();
    this.locations.clear();
  }

  /** Forgets what was asked from the module file `file` (deleted). */
  drop(file: string): void {
    const keys = this.entriesOf.get(file);
    if (!keys) return;
    for (const key of keys) this.entries.delete(key);
    this.entriesOf.delete(file);
  }

  /**
   * Whether every Solid specifier `code` (the module `importer`: its full id, query included)
   * may load, and every import inside Solid's packages from there, resolves through `resolve`
   * (the pipeline of the environment compiling it, hooks included) to Solid 2's installed
   * packages. With `byKind` (a build: rolldown passes each import's `kind`), a specifier is
   * asked once per way the module may import it. See the module documentation for what is
   * asked, and why each answer proves it.
   */
  async kept(
    resolve: Resolve,
    environment: IdentityEnvironment | undefined,
    importer: string,
    code: string,
    jsx: boolean,
    byKind = false,
  ): Promise<boolean> {
    if (this.underTestRunner) return false;
    const asked = SOLID_PACKAGES.filter(
      (name) => code.includes(name) || (jsx && name === '@solidjs/web'),
    );
    const kinds = byKind ? kindsIn(code) : (['import-statement'] as const);
    const file = importer.replace(/[?#].*$/, '');
    try {
      // Every ask of the module at once: its specifiers, each kind, then each entry's walk as
      // soon as that entry is known.
      const proven = await Promise.all(
        asked.flatMap((name) =>
          kinds.map(async (kind) => {
            const key = `${environment?.name ?? ''}\0${name}\0${kind}\0${importer}`;
            let entry = this.entries.get(key);
            if (!entry) {
              entry = this.entry(resolve, environment, name, importer, name, kind).catch(
                () => false,
              );
              this.entries.set(key, entry);
              let keys = this.entriesOf.get(file);
              if (!keys) this.entriesOf.set(file, (keys = new Set()));
              keys.add(key);
            }
            const target = await entry;
            if (typeof target !== 'string') return target;
            return this.walk(resolve, environment, target, byKind);
          }),
        ),
      );
      return proven.every(Boolean);
    } catch {
      return false;
    }
  }

  /**
   * Where `specifier` (of the package `name`) resolves from `importer`: the real path of a
   * file of that package, Solid 2's by its manifest; `true` for an import left to Node at
   * run time in a server environment (no hook of Vite's runs there); `false` for anything
   * else.
   */
  private async entry(
    resolve: Resolve,
    environment: IdentityEnvironment | undefined,
    name: string,
    importer: string,
    specifier: string,
    kind: ImportKind,
  ): Promise<string | boolean> {
    const resolved = await resolve(specifier, importer, kind);
    if (!resolved || resolved.id.startsWith('\0')) return false;
    if (resolved.external) {
      // A server's external bare import is Node's to resolve at run time, by the installed
      // packages' layout: no plugin's hook applies there. The copy Node finds from where the
      // code runs must be Solid 2's, by its manifest (`runsFrom`). Anywhere else (an import
      // map in the browser, a path) the runtime may load anything.
      if (environment?.config?.consumer !== 'server' || resolved.id !== specifier) return false;
      const installed = this.installedFrom(runsFrom(environment, importer, name), name);
      return installed !== undefined && this.manifest(installed);
    }
    return this.located(environment, name, resolved.id);
  }

  /**
   * The real path of the file of Solid's package `name` that the resolved `id` (not external)
   * loads, Solid 2's by its manifest; `false` for anything else. It reads the id alone, not
   * the importer, so a location once proven is kept for every module whose ask lands on it.
   */
  private located(
    environment: IdentityEnvironment | undefined,
    name: string,
    id: string,
  ): string | false {
    const key = `${environment?.name ?? ''}\0${name}\0${id}`;
    const known = this.locations.get(key);
    if (known !== undefined) return known;
    const located = this.locate(environment, name, id);
    // A no may be an optimized dependency not yet in the optimizer's metadata: asked again.
    if (located !== false) this.locations.set(key, located);
    return located;
  }

  private locate(
    environment: IdentityEnvironment | undefined,
    name: string,
    id: string,
  ): string | false {
    let file = id.replace(/[?#].*$/, '');
    if (environment?.depsOptimizer?.isOptimizedDepFile(file)) {
      if (optimizerPlugins(environment)) return false;
      const { optimized, discovered } = environment.depsOptimizer.metadata;
      const info = [...Object.values(optimized), ...Object.values(discovered)].find(
        (info) => path.resolve(info.file) === path.resolve(file),
      );
      if (!info?.src) return false;
      file = info.src;
    }
    if (!path.isAbsolute(file)) return false;
    const real = this.realpath(file);
    if (real === null) return false;
    const installed = installedSolidPackage(real);
    if (installed?.name !== name || !this.manifest(installed)) return false;
    return real;
  }

  private realpath(file: string): string | null {
    let real = this.realpaths.get(file);
    if (real === undefined) {
      try {
        real = realpathSync(file);
      } catch {
        real = null;
      }
      this.realpaths.set(file, real);
    }
    return real;
  }

  /** The copy of the package `name` Node's lookup finds from the directory `directory`. */
  private installedFrom(
    directory: string,
    name: string,
  ): { name: string; dir: string } | undefined {
    for (;;) {
      const candidate = path.join(directory, 'node_modules', name);
      try {
        const installed = installedSolidPackage(path.join(realpathSync(candidate), 'package.json'));
        if (installed?.name === name) return installed;
      } catch {}
      const parent = path.dirname(directory);
      if (parent === directory) return undefined;
      directory = parent;
    }
  }

  /** Whether the manifest at the package's root names it, at a Solid 2 version. */
  private manifest({ name, dir }: { name: string; dir: string }): boolean {
    let known = this.manifests.get(dir);
    if (known === undefined) {
      try {
        const manifest = JSON.parse(readFileSync(path.join(dir, 'package.json'), 'utf8'));
        known = manifest?.name === name && /^2\./.test(String(manifest?.version));
      } catch {
        known = false;
      }
      this.manifests.set(dir, known);
    }
    return known;
  }

  /** Whether every import inside Solid's packages from `entry` on stays in them. */
  private walk(
    resolve: Resolve,
    environment: IdentityEnvironment | undefined,
    entry: string,
    byKind: boolean,
  ): Promise<boolean> {
    const key = `${environment?.name ?? ''}\0${byKind}\0${entry}`;
    let known = this.walks.get(key);
    if (!known) {
      known = this.walkFrom(resolve, environment, entry, byKind).catch(() => false);
      this.walks.set(key, known);
    }
    return known;
  }

  private async walkFrom(
    resolve: Resolve,
    environment: IdentityEnvironment | undefined,
    entry: string,
    byKind: boolean,
  ): Promise<boolean> {
    // Level by level, each level's files and their imports asked at once.
    const seen = new Set([entry]);
    let frontier = [entry];
    while (frontier.length > 0) {
      if (seen.size > MAX_FILES) return false;
      const found = await Promise.all(
        frontier.map(async (file) => {
          const own = installedSolidPackage(file)!;
          const imports = importsOf(file);
          if (!imports) return [false as const];
          // Without `byKind` (dev), one ask answers every kind of import of a specifier.
          const asked = byKind
            ? imports
            : [...new Set(imports.map((item) => item.specifier))].map((specifier) => ({
                specifier,
                kind: 'import-statement' as const,
              }));
          return Promise.all(
            asked.map(({ specifier, kind }) => {
              const relative = specifier.startsWith('.') || specifier.startsWith('/');
              const name = relative ? own.name : solidPackageOf(specifier);
              // Another package's import is not Solid's identity.
              if (!name) return true as const;
              return this.entry(resolve, environment, name, file, specifier, kind);
            }),
          );
        }),
      );
      frontier = [];
      for (const target of found.flat()) {
        if (target === false) return false;
        if (typeof target === 'string' && !seen.has(target)) {
          seen.add(target);
          frontier.push(target);
        }
      }
    }
    return true;
  }
}

/**
 * The ways a module may import a specifier it names (`kept`'s `byKind`): always as a static
 * import (the compile's output imports `@solidjs/web` so), and also dynamically or through
 * `require` when its text may hold one. Asking a kind the module does not use only asks more.
 */
function kindsIn(code: string): ImportKind[] {
  const kinds: ImportKind[] = ['import-statement'];
  if (/(?<![\w$.])import\s*\(/.test(code) || /\bimport\s*\/[*/]/.test(code)) {
    kinds.push('dynamic-import');
  }
  if (/require/.test(code) || /\\u/.test(code)) kinds.push('require-call');
  return kinds;
}

/**
 * The directory from which Node looks up a server's external import of the package `name` at
 * run time: a build's output folder (the module's code runs from there); in dev, the module
 * runner resolves an external from the module's own file, or from the root for a package in
 * `resolve.dedupe` (as Vite's `fetchModule` does).
 */
function runsFrom(environment: IdentityEnvironment, importer: string, name: string): string {
  const config = environment.config!;
  const root = config.root ?? process.cwd();
  if (config.command === 'build') return path.resolve(root, config.build?.outDir ?? 'dist');
  if (config.resolve?.dedupe?.includes(name)) return root;
  return path.dirname(importer.replace(/[?#].*$/, ''));
}

/** Whether the environment's dependency optimizer runs plugins of the project's own. */
function optimizerPlugins(environment: IdentityEnvironment): boolean {
  const options = environment.config?.optimizeDeps;
  const named = (plugins: unknown) =>
    (Array.isArray(plugins) ? plugins.flat(Infinity) : plugins ? [plugins] : []).filter(
      (plugin: any) => plugin && !String(plugin.name ?? '').startsWith('solid:'),
    );
  return (
    named(options?.rolldownOptions?.plugins).length > 0 ||
    named(options?.esbuildOptions?.plugins).length > 0
  );
}

/** How a module imports a specifier, as rolldown's `resolveId` hooks see it (`kind`). */
export type ImportKind = 'import-statement' | 'dynamic-import' | 'require-call';

/** One import of a file: its specifier, and how it is imported. */
interface Import {
  specifier: string;
  kind: ImportKind;
}

/**
 * What each file of Solid's packages imports (`importsOf`), for the process: what a file's text
 * imports depends on no plugin, so every plugin instance (each dev server, each build) reads
 * it once. Keyed by the file's size and modification time, so a reinstall reads it again.
 */
const parsedImports = new Map<string, { key: string; imports: Import[] | null }>();

/**
 * The specifiers `file` imports that a `resolveId` hook sees: static imports and re-exports,
 * dynamic imports and `require` calls of a string literal (one of a computed value is left to
 * the runtime as written). `null` when it does not parse.
 *
 * Read synchronously: a dev server's compiles run on libuv's thread pool (napi `AsyncTask`),
 * where an asynchronous read waits behind every queued compile while the modules that asked
 * wait on this walk. The files are Solid's own few, each read once per process.
 */
function importsOf(file: string): Import[] | null {
  const stats = statSync(file);
  const key = `${stats.size}:${stats.mtimeMs}`;
  const known = parsedImports.get(file);
  if (known?.key === key) return known.imports;
  const imports = parseImports(file);
  parsedImports.set(file, { key, imports });
  return imports;
}

/**
 * Whether `code` may call `require`: a `require` token outside the comments (`comments`, as
 * the parser found them), or an escape of one of its letters (an identifier may spell
 * `require` with escapes). A `require` in a string (`"…requires both…"` does not count, but
 * `"… require …"` does) only costs the full read below.
 */
function mayCallRequire(
  code: string,
  comments: readonly { start: number; end: number }[],
): boolean {
  if (/\\u(?:\{0*(?:72|65|71|75|69)\}|00(?:72|65|71|75|69))/i.test(code)) return true;
  for (const match of code.matchAll(/(?<![\w$])require(?![\w$])/g)) {
    const at = match.index;
    if (!comments.some((comment) => comment.start <= at && at < comment.end)) return true;
  }
  return false;
}

function parseImports(file: string): Import[] | null {
  const code = readFileSync(file, 'utf8');
  let parsed: any;
  try {
    parsed = parseSync(file, code);
    if (parsed.errors?.length) return null;
  } catch {
    return null;
  }
  const found = new Map<string, Import>();
  const add = (specifier: string, kind: ImportKind) =>
    found.set(`${kind}\0${specifier}`, { specifier, kind });
  // The parser's module record lists what an ES module imports, re-exports and imports
  // dynamically, as written; a module that may call `require` is read in full (its calls).
  if (!mayCallRequire(code, parsed.comments ?? [])) {
    const module = parsed.module;
    for (const entry of module.staticImports) add(entry.moduleRequest.value, 'import-statement');
    for (const entry of module.staticExports) {
      for (const item of entry.entries) {
        if (item.moduleRequest) add(item.moduleRequest.value, 'import-statement');
      }
    }
    for (const entry of module.dynamicImports) {
      const request = code.slice(entry.moduleRequest.start, entry.moduleRequest.end);
      // A string literal; a computed URL is left to the runtime (see `importsOf`).
      const literal = /^(['"])([^'"\\]*)\1$/.exec(request);
      if (literal) add(literal[2], 'dynamic-import');
      else if (/^[`'"]/.test(request)) return null;
    }
    return [...found.values()];
  }
  let ast: any;
  try {
    ast = parseAst(code);
  } catch {
    return null;
  }
  const literal = (node: any) =>
    node?.type === 'Literal' && typeof node.value === 'string' ? (node.value as string) : null;
  const visit = (node: any): void => {
    if (node == null || typeof node !== 'object') return;
    if (Array.isArray(node)) {
      for (const child of node) visit(child);
      return;
    }
    switch (node.type) {
      case 'ImportDeclaration':
      case 'ExportAllDeclaration':
      case 'ExportNamedDeclaration': {
        const source = literal(node.source);
        if (source != null) add(source, 'import-statement');
        break;
      }
      case 'ImportExpression': {
        const source = literal(node.source);
        if (source != null) add(source, 'dynamic-import');
        break;
      }
      case 'CallExpression':
        if (node.callee?.type === 'Identifier' && node.callee.name === 'require') {
          const source = literal(node.arguments?.[0]);
          if (source != null) add(source, 'require-call');
        }
        break;
    }
    for (const key in node) {
      if (key !== 'type' && key !== 'start' && key !== 'end') visit(node[key]);
    }
  };
  visit(ast.body);
  return [...found.values()];
}
