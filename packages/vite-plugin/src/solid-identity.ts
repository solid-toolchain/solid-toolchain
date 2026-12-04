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
//   keyed on `ssr` differ), with no options in dev (import analysis passes none) and
//   `kind: 'import-statement'` in a build (rolldown's, for an `import`). One answer per
//   (environment, specifier, module id), nothing shared between modules: a hook may answer
//   per file (`vite-tsconfig-paths` picks a solution-style tsconfig's project by its
//   `include`/`exclude`, per file). A specifier the module does not name is not asked, except `@solidjs/web`
//   in a JSX module (the transform's output imports it). An optimized dependency (dev client:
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
// lockfile changed. That includes a no from a resolve that failed (an optimizer re-run, a file
// the hook reads appearing later): sticky until then, which only drops reports.

import { readFile, stat } from 'fs/promises';
import { realpathSync } from 'fs';
import path from 'path';
import { parseAstAsync, parseSync } from 'vite';

/** Solid 2's packages, whose identity the rules read (`Redirected::SPECIFIERS`). */
export const SOLID_PACKAGES = ['solid-js', '@solidjs/signals', '@solidjs/web'] as const;

/** What `this.resolve` answers: Rollup's `ResolvedId`, or nothing. */
type Resolved = { id: string; external?: boolean | 'absolute' | 'relative' } | null | undefined;
/** `this.resolve` of the environment compiling the module, with the options Vite's own import
 * resolution passes (see the module documentation). */
type Resolve = (specifier: string, importer: string) => Promise<Resolved>;

/** What the checks read of the environment that compiles the module. */
export interface IdentityEnvironment {
  name: string;
  config?: {
    consumer?: string;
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
  /** Where each Solid specifier resolves, by environment, specifier and module id. */
  private entries = new Map<string, Promise<string | boolean>>();
  /** The verdict of each walk, by environment and entry file. */
  private walks = new Map<string, Promise<boolean>>();
  /** Whether each package directory's manifest is Solid 2's of that name. */
  private manifests = new Map<string, Promise<boolean>>();

  /**
   * @param underTestRunner The modules run under Vitest, whose `vi.mock` replaces modules after
   *   resolution: nothing is proven.
   */
  constructor(private readonly underTestRunner: boolean) {}

  /** Forgets every answer: a manifest, a tsconfig or a lockfile changed. */
  forget(): void {
    this.entries.clear();
    this.walks.clear();
    this.manifests.clear();
  }

  /**
   * Whether every Solid specifier `code` (the module `importer`: its full id, query included)
   * may load, and every import
   * inside Solid's packages from there, resolves through `resolve` (the pipeline of the
   * environment compiling it, hooks included) to Solid 2's installed packages. See the
   * module documentation for what is asked, and why each answer proves it.
   */
  async kept(
    resolve: Resolve,
    environment: IdentityEnvironment | undefined,
    importer: string,
    code: string,
    jsx: boolean,
  ): Promise<boolean> {
    if (this.underTestRunner) return false;
    const asked = SOLID_PACKAGES.filter(
      (name) => code.includes(name) || (jsx && name === '@solidjs/web'),
    );
    try {
      const entries = await Promise.all(
        asked.map((name) => {
          const key = `${environment?.name ?? ''}\0${name}\0${importer}`;
          let entry = this.entries.get(key);
          if (!entry) {
            entry = this.entry(resolve, environment, name, importer, name).catch(() => false);
            this.entries.set(key, entry);
          }
          return entry;
        }),
      );
      if (entries.some((entry) => entry === false)) return false;
      const walks = await Promise.all(
        entries.map((entry) =>
          typeof entry === 'string' ? this.walk(resolve, environment, entry) : true,
        ),
      );
      return walks.every(Boolean);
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
  ): Promise<string | boolean> {
    const resolved = await resolve(specifier, importer);
    if (!resolved || resolved.id.startsWith('\0')) return false;
    if (resolved.external) {
      // A server's external bare import is Node's to resolve at run time, by the installed
      // packages' layout: no plugin's hook applies there. The copy Node finds from the module's
      // directory (the output's, in a project with one copy) must be Solid 2's, by its
      // manifest. Anywhere else (an import map in the browser, a path) the runtime may load
      // anything.
      if (environment?.config?.consumer !== 'server' || resolved.id !== specifier) return false;
      const installed = this.installedFrom(importer, name);
      return installed !== undefined && (await this.manifest(installed));
    }
    let file = resolved.id.replace(/[?#].*$/, '');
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
    try {
      file = realpathSync(file);
    } catch {
      return false;
    }
    const installed = installedSolidPackage(file);
    if (installed?.name !== name || !(await this.manifest(installed))) return false;
    return file;
  }

  /** The copy of the package `name` Node's lookup finds from the module `importer`. */
  private installedFrom(importer: string, name: string): { name: string; dir: string } | undefined {
    let directory = path.dirname(importer.replace(/[?#].*$/, ''));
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
  private manifest({ name, dir }: { name: string; dir: string }): Promise<boolean> {
    let known = this.manifests.get(dir);
    if (!known) {
      known = readFile(path.join(dir, 'package.json'), 'utf8')
        .then((text) => {
          const manifest = JSON.parse(text);
          return manifest?.name === name && /^2\./.test(String(manifest?.version));
        })
        .catch(() => false);
      this.manifests.set(dir, known);
    }
    return known;
  }

  /** Whether every import inside Solid's packages from `entry` on stays in them. */
  private walk(
    resolve: Resolve,
    environment: IdentityEnvironment | undefined,
    entry: string,
  ): Promise<boolean> {
    const key = `${environment?.name ?? ''}\0${entry}`;
    let known = this.walks.get(key);
    if (!known) {
      known = this.walkFrom(resolve, environment, entry).catch(() => false);
      this.walks.set(key, known);
    }
    return known;
  }

  private async walkFrom(
    resolve: Resolve,
    environment: IdentityEnvironment | undefined,
    entry: string,
  ): Promise<boolean> {
    // Level by level, each level's files and their imports asked at once.
    const seen = new Set([entry]);
    let frontier = [entry];
    while (frontier.length > 0) {
      if (seen.size > MAX_FILES) return false;
      const found = await Promise.all(
        frontier.map(async (file) => {
          const own = installedSolidPackage(file)!;
          const specifiers = await importsOf(file);
          if (!specifiers) return [false as const];
          return Promise.all(
            specifiers.map((specifier) => {
              const relative = specifier.startsWith('.') || specifier.startsWith('/');
              const name = relative ? own.name : solidPackageOf(specifier);
              // Another package's import is not Solid's identity.
              if (!name) return true as const;
              return this.entry(resolve, environment, name, file, specifier);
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

/**
 * What each file of Solid's packages imports (`importsOf`), for the process: what a file's text
 * imports depends on no plugin, so every plugin instance (each dev server, each build) reads
 * it once. Keyed by the file's size and modification time, so a reinstall reads it again.
 */
const parsedImports = new Map<string, { key: string; imports: Promise<string[] | null> }>();

/**
 * The specifiers `file` imports that a `resolveId` hook sees: static imports and re-exports,
 * dynamic imports and `require` calls of a string literal (one of a computed value is left to
 * the runtime as written). `null` when it does not parse.
 */
async function importsOf(file: string): Promise<string[] | null> {
  const stats = await stat(file);
  const key = `${stats.size}:${stats.mtimeMs}`;
  const known = parsedImports.get(file);
  if (known?.key === key) return known.imports;
  const imports = parseImports(file);
  parsedImports.set(file, { key, imports });
  return imports;
}

async function parseImports(file: string): Promise<string[] | null> {
  const code = await readFile(file, 'utf8');
  // The parser's module record lists what an ES module imports, re-exports and imports
  // dynamically, as written; a module that names `require` is read in full (its calls).
  if (!code.includes('require')) {
    let module: any;
    try {
      const parsed: any = parseSync(file, code);
      if (parsed.errors?.length) return null;
      module = parsed.module;
    } catch {
      return null;
    }
    const found = new Set<string>();
    for (const entry of module.staticImports) found.add(entry.moduleRequest.value);
    for (const entry of module.staticExports) {
      for (const item of entry.entries) {
        if (item.moduleRequest) found.add(item.moduleRequest.value);
      }
    }
    for (const entry of module.dynamicImports) {
      const request = code.slice(entry.moduleRequest.start, entry.moduleRequest.end);
      // A string literal; a computed URL is left to the runtime (see `importsOf`).
      const literal = /^(['"])([^'"\\]*)\1$/.exec(request);
      if (literal) found.add(literal[2]);
      else if (/^[`'"]/.test(request)) return null;
    }
    return [...found];
  }
  let ast: any;
  try {
    ast = await parseAstAsync(code);
  } catch {
    return null;
  }
  const found = new Set<string>();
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
        if (source != null) found.add(source);
        break;
      }
      case 'ImportExpression': {
        const source = literal(node.source);
        if (source != null) found.add(source);
        break;
      }
      case 'CallExpression':
        if (node.callee?.type === 'Identifier' && node.callee.name === 'require') {
          const source = literal(node.arguments?.[0]);
          if (source != null) found.add(source);
        }
        break;
    }
    for (const key in node) {
      if (key !== 'type' && key !== 'start' && key !== 'end') visit(node[key]);
    }
  };
  visit(ast.body);
  return [...found];
}
