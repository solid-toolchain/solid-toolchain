// The project store in the dev server and in builds with the cross-module rule (fork addition,
// ARCHITECTURE.md D10). The compiler's `DevProject` holds every module Vite transforms, each
// recorded from its own compile (one parse for both), and runs the cross-module rules
// (`solid/no-accessor-as-prop`) over D8's module summaries. This file feeds it and answers what
// it asks:
//
// - Resolution is Vite's: the store defers every import until a rule steps through it, then the
//   plugin resolves that specifier through Vite's plugin container (aliases, virtual modules,
//   other plugins' `resolveId`) and hands the answer back.
// - A module a question needs that Vite has not transformed yet (a barrel the plugin's filters
//   skip, a dependency the browser has not requested) is loaded the way Vite loads it (the
//   plugin container's `load`, else the file) and parsed by the store.
// - An edit reaches the store through the module's next transform (the browser re-imports it in
//   the same hot update); a file no transform picks up shortly after Vite saw it change is read
//   from disk. Deletes and creations re-resolve what the questions read.
// - What changes is reported: a cross-module warning appears in an importer when a dependency's
//   summary makes it true, and the API reflects its disappearance after a fix.
// - Solid's identity is the module checks' (#122): the rules read it from specifiers alone
//   (`createSignal` imported from `solid-js` makes a signal), so where another plugin's
//   `resolveId` hook may redirect Solid's specifiers, a diagnostic is reported only once the
//   host proved Solid's identity for every module it rests on (`StoreHost.identity`: the
//   reporting module, and the module declaring an imported signal). Asked only for a
//   diagnostic the store would report; one resting on an unproven identity is never reported.
import { readFile } from 'node:fs/promises';
import type { Diagnostic, DevProject } from '@yumemi-thomas/solid-toolchain-compiler';

/** The extensions the store reads as modules (others are assets: external to it). */
const MODULE_ID = /\.(?:[mc]?[jt]sx?|tsrx)$/i;

/**
 * How long an edit waits for its module's transform (the browser's re-import after the hot
 * update) before the store reads the file itself.
 */
export const STALE_FLUSH_MS = 250;

export interface StoreHost {
  /** Vite's answer for `specifier` imported by `importer` (ids as Vite names modules). */
  resolve(
    specifier: string,
    importer: string,
  ): Promise<{ id: string; external?: boolean | string } | null | undefined>;
  /** The module's code before transforms, as Vite loads it; `null` when none. */
  load(id: string): Promise<string | null>;
  /** A diagnostic of `id` the store did not report before (`text` is the file's). */
  report(id: string, text: string, diagnostic: Diagnostic): void;
  /** Extensions of other front ends the store loads like modules (`.rx`). */
  moduleExtensions?: string[];
  /**
   * Whether Solid's identity is proven for the module `id` (`text`: its code as the store
   * holds it): its Solid specifiers, and Solid's own imports from there, land in Solid's
   * installed packages. Left out: Solid's by premise (no plugin's hook may redirect them).
   */
  identity?(id: string, text: string): Promise<boolean>;
}

/** One file's diagnostics as the compiler's store gives them, before the identity is proven. */
interface Drained {
  path: string;
  text?: string;
  diagnostics: Diagnostic[];
  /** Per diagnostic, the store paths whose Solid identity it rests on. */
  restsOn?: string[][];
}

/** A module id as the store keys it: an id without a module extension (a virtual module) reads as TSX. */
export function storePath(id: string): string {
  return MODULE_ID.test(id) ? id : `${id}.tsx`;
}

/**
 * Why the store parses a module itself: the plugin compiled it another way than the one
 * native compile of its source (`compiled`: a rewrite ahead of the compile, TSRX or another
 * front end, Babel); a script the plugin runs only passes on (`script`); a module a rule
 * needs that no compile gave yet (`demand`); an edit no transform picked up (`edit`).
 */
export type LoadReason = 'compiled' | 'script' | 'demand' | 'edit';

export class ProjectStore {
  readonly project: DevProject;
  #host: StoreHost;
  /** Store path to Vite id, for the modules whose store path differs. */
  #ids = new Map<string, string>();
  /** The store's own loads in flight. */
  #pending = new Set<Promise<unknown>>();
  #pumping: Promise<void> | null = null;
  #again = false;
  /** Files Vite saw change that no transform has recorded since, with their flush timer. */
  #stale = new Map<string, ReturnType<typeof setTimeout>>();
  /** Their files on disk. */
  #files = new Map<string, string>();
  /** Per store path, the keys of the diagnostics reported last. */
  #reported = new Map<string, Set<string>>();
  /** Per store path, the diagnostics now. */
  #current = new Map<string, Diagnostic[]>();
  /** Per store path, the store's diagnostics before the identity filter (only with a host's). */
  #drained = new Map<string, Drained>();
  /** Every file's diagnostics to be filtered again (the host's identity answers changed). */
  #reverify = false;
  #closed = false;
  /** Why the store parsed files itself, by reason (the rest it took from their compiles). */
  readonly loads: Record<LoadReason, number> = { compiled: 0, script: 0, demand: 0, edit: 0 };
  /** While paused (a build's transforms), changes wait in the store for `settled`. */
  #paused = false;

  constructor(project: DevProject, host: StoreHost) {
    this.project = project;
    this.#host = host;
  }

  /** `id` as the store keys it, remembered for the way back. */
  path(id: string): string {
    const key = storePath(id);
    if (key !== id) this.#ids.set(key, id);
    return key;
  }

  #id(path: string): string {
    return this.#ids.get(path) ?? path;
  }

  /**
   * The compile of a module Vite transforms, recording it in the store from the same session
   * (`compiler.transformAsync`'s result).
   */
  async compile<T>(code: string, options: object, id: string): Promise<T> {
    const path = this.path(id);
    this.#fresh(path);
    const result = await this.project.transformAsync(code, options as any, path);
    this.schedule();
    return result as T;
  }

  /** A module the store parses itself: one the plugin compiles another way, or loaded on demand. */
  load(id: string, text: string, reason: LoadReason): void {
    this.loads[reason]++;
    const path = this.path(id);
    this.#fresh(path);
    this.#track(this.project.updateAsync(path, text));
    this.schedule();
  }

  #track(promise: Promise<unknown>) {
    const tracked = promise.catch(() => undefined).finally(() => this.#pending.delete(tracked));
    this.#pending.add(tracked);
  }

  #fresh(path: string) {
    const timer = this.#stale.get(path);
    if (timer) {
      clearTimeout(timer);
      this.#stale.delete(path);
    }
    this.#files.delete(path);
  }

  /** Vite saw `file` change: its next transform records it, else the store reads it shortly. */
  changed(file: string) {
    const path = this.path(file);
    if (this.#closed || this.#stale.has(path) || !this.project.holds(path)) return;
    const timer = setTimeout(() => this.#flush(path, file), STALE_FLUSH_MS);
    timer.unref?.();
    this.#stale.set(path, timer);
    this.#files.set(path, file);
  }

  /** An edit no transform recorded: the store reads the file. */
  #flush(path: string, file: string) {
    this.#fresh(path);
    this.#files.delete(path);
    this.loads.edit++;
    // Not chained to the pump: the pump waits for the store's loads.
    this.#track(
      readFile(file, 'utf-8').then(
        (text) => this.project.updateAsync(path, text),
        () => this.removed(file),
      ),
    );
    this.schedule();
  }

  /** A file was deleted (or renamed away). */
  removed(file: string) {
    if (this.#closed) return;
    const path = this.path(file);
    this.#fresh(path);
    this.project.remove(path);
    this.project.resolveAll();
    this.schedule();
  }

  /**
   * A config changed (the compiler has read it again): every import resolves again, and a
   * JavaScript module whose `checkJs` changed is checked again.
   */
  configChanged() {
    if (this.#closed) return;
    this.project.resolveAll();
    this.schedule();
  }

  /** A file was created (or renamed here): an import may now resolve to it. */
  added(file: string) {
    if (this.#closed || !this.#isModule(file)) return;
    this.project.resolveAll();
    this.schedule();
  }

  #isModule(id: string) {
    return (
      MODULE_ID.test(id) ||
      !!this.#host.moduleExtensions?.some((extension) => id.endsWith(extension))
    );
  }

  /**
   * Holds every resolution and report until `resume` (a build answers the store's questions
   * once its modules are transformed, through `buildEnd`'s context).
   */
  pause() {
    this.#paused = true;
  }

  resume() {
    this.#paused = false;
  }

  /** Answers what the store asks, reports what changed; one run at a time. */
  schedule(): Promise<void> {
    if (this.#closed || this.#paused) return Promise.resolve();
    if (this.#pumping) {
      this.#again = true;
      return this.#pumping;
    }
    this.#pumping = (async () => {
      try {
        do {
          this.#again = false;
          await this.#pump();
        } while (this.#again && !this.#closed);
      } finally {
        this.#pumping = null;
      }
    })();
    return this.#pumping;
  }

  async #pump() {
    // A chain of re-exports asks one level per round; a bound keeps a broken host finite.
    for (let round = 0; round < 64 && !this.#closed; round++) {
      while (this.#pending.size > 0) await Promise.all(this.#pending);
      const { resolve, load, changed } = this.project.drain();
      if (this.#reverify) {
        this.#reverify = false;
        const named = new Set(changed.map((entry) => entry.path));
        changed.push(...[...this.#drained.values()].filter((entry) => !named.has(entry.path)));
      }
      await this.#publish(changed);
      if (this.#closed) return;
      if (resolve.length === 0 && load.length === 0) return;
      const answers = await Promise.all(
        resolve.map(async ([importer, specifier]) => {
          let resolved: Awaited<ReturnType<StoreHost['resolve']>> = null;
          try {
            resolved = await this.#host.resolve(specifier, this.#id(importer));
          } catch {
            resolved = null;
          }
          return [importer, specifier, ...this.#classify(resolved)] as [
            string,
            string,
            'file' | 'external' | 'unresolved',
            string,
          ];
        }),
      );
      if (this.#closed) return;
      this.project.answer(answers);
      const unloadable: string[] = [];
      await Promise.all(
        load.map(async (path) => {
          let text: string | null = null;
          try {
            text = await this.#host.load(this.#id(path));
          } catch {
            text = null;
          }
          if (this.#closed) return;
          if (text == null) unloadable.push(path);
          else {
            this.loads.demand++;
            this.#track(this.project.updateAsync(path, text));
          }
        }),
      );
      // Gone, or another plugin's module without code: the imports naming it stay
      // unresolved for the store until a file is there.
      if (unloadable.length > 0 && !this.#closed) this.project.unloadable(unloadable);
    }
  }

  #classify(
    resolved: Awaited<ReturnType<StoreHost['resolve']>>,
  ): ['file' | 'external' | 'unresolved', string] {
    if (!resolved) return ['unresolved', ''];
    const { id } = resolved;
    if (resolved.external || /[\\/]node_modules[\\/]/.test(id)) return ['external', ''];
    // A query names a variant (`?raw`, `?url`, a CSS module): not a module the store reads.
    if (id.includes('?')) return ['external', ''];
    if (!id.startsWith('\0') && !this.#isModule(id)) return ['external', ''];
    return ['file', this.path(id)];
  }

  async #publish(changed: Drained[]) {
    // The identity a diagnostic rests on, asked once per module and publish (the host keeps
    // its answers).
    const asked = new Map<string, Promise<boolean>>();
    const proven = (path: string, text: string | undefined): Promise<boolean> => {
      let known = asked.get(path);
      if (!known) {
        const code = text ?? this.project.text(path);
        known =
          code == null
            ? Promise.resolve(false)
            : this.#host.identity!(this.#id(path), code).catch(() => false);
        asked.set(path, known);
      }
      return known;
    };
    const filtered = await Promise.all(
      changed.map(async (entry): Promise<[Drained, Diagnostic[]]> => {
        if (!this.#host.identity) return [entry, entry.diagnostics];
        if (entry.diagnostics.length > 0) this.#drained.set(entry.path, entry);
        else this.#drained.delete(entry.path);
        const kept = await Promise.all(
          entry.diagnostics.map(async (_, index) => {
            const on = entry.restsOn?.[index] ?? [entry.path];
            const answers = await Promise.all(
              on.map((path) => proven(path, path === entry.path ? entry.text : undefined)),
            );
            return answers.every(Boolean);
          }),
        );
        return [entry, entry.diagnostics.filter((_, index) => kept[index])];
      }),
    );
    if (this.#closed) return;
    for (const [{ path, text }, diagnostics] of filtered) {
      const before = this.#reported.get(path) ?? new Set<string>();
      const now = new Set<string>();
      for (const diagnostic of diagnostics) {
        const key = `${diagnostic.code}\0${diagnostic.start}\0${diagnostic.end}\0${diagnostic.message}`;
        now.add(key);
        if (!before.has(key)) this.#host.report(this.#id(path), text ?? '', diagnostic);
      }
      if (diagnostics.length > 0) {
        this.#reported.set(path, now);
        this.#current.set(path, diagnostics);
      } else {
        this.#reported.delete(path);
        this.#current.delete(path);
      }
    }
  }

  /**
   * The host's identity answers changed (it forgot them: a manifest, a tsconfig or a lockfile
   * changed): every diagnostic is filtered again on the next run.
   */
  identityChanged() {
    if (this.#closed || !this.#host.identity || this.#drained.size === 0) return;
    this.#reverify = true;
    this.schedule();
  }

  /**
   * Resolves when the store reflects every change it was told of (an edit still waiting for
   * its transform is read now) and has answered and reported what follows.
   */
  async settled(): Promise<void> {
    for (let round = 0; round < 64; round++) {
      for (const [path, file] of [...this.#files]) this.#flush(path, file);
      while (this.#pending.size > 0) await Promise.all(this.#pending);
      await this.schedule();
      if (this.#pending.size === 0 && this.#stale.size === 0 && !this.#pumping) return;
    }
  }

  /** The cross-module diagnostics of the module `id` as last reported (empty when none). */
  diagnostics(id: string): Diagnostic[] {
    return this.#current.get(storePath(id)) ?? [];
  }

  /** Every module with cross-module diagnostics, by Vite id. */
  all(): Map<string, Diagnostic[]> {
    return new Map([...this.#current].map(([path, list]) => [this.#id(path), list]));
  }

  close() {
    this.#closed = true;
    for (const timer of this.#stale.values()) clearTimeout(timer);
    this.#stale.clear();
    this.#files.clear();
  }
}
