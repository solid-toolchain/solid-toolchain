// The compiler's diagnostics in Vite (fork addition). A native compile error is raised through
// the plugin context at its position in the module Vite gave the hook, with a code frame; the
// compiler's stable `code` and its `diagnostics` (with their fix suggestions) stay on the error
// for the overlay and tools to read. The compiler's warnings, and the lint rules' findings
// (`checks`, ARCHITECTURE.md D6), become Vite warnings: once per problem and file version, so
// the client and SSR environments compiling the same file report it once.
import { originalPositionFor, TraceMap } from '@jridgewell/trace-mapping';
import type { Diagnostic } from '@yumemi-thomas/solid-toolchain-compiler';
import type { Rolldown } from 'vite';

type Context = Pick<Rolldown.TransformPluginContext, 'error' | 'warn'>;

/** Where a diagnostic is in the module Vite gave the hook. */
interface Location {
  line: number;
  column: number;
}

/** What the reports need beside the compile. */
export interface ReportOptions {
  /** The module's file, as Vite names it in its messages. */
  id: string;
  /**
   * The map from `source` to the code the compiler read, when an earlier step (asset URLs, CSS
   * module classes, a Babel support pass) rewrote it: positions are mapped back through it.
   */
  map?: () => object | string | null;
  /** The warnings already reported, so each is reported once per file version. */
  reported?: ReportedDiagnostics;
  /**
   * Put the location and the code frame in a warning's message: `vite build` prints only the
   * message of a warning (the dev server prints its `loc` and `frame` itself).
   */
  inlineLocation?: boolean;
}

/**
 * The warnings reported per file and version. A version is the source Vite gave the hook: an
 * edit reports the file's problems again, and the client and SSR environments compiling the
 * same text report each problem once. Only files with warnings are held.
 */
export class ReportedDiagnostics {
  #files = new Map<string, { source: string; keys: Set<string> }>();

  /** True the first time this problem is seen in this version of the file. */
  first(id: string, source: string, diagnostic: Diagnostic): boolean {
    let file = this.#files.get(id);
    if (!file || file.source !== source) {
      file = { source, keys: new Set() };
      this.#files.set(id, file);
    }
    const key = `${diagnostic.code}\0${diagnostic.start}\0${diagnostic.end}\0${diagnostic.message}`;
    if (file.keys.has(key)) return false;
    file.keys.add(key);
    return true;
  }

  /**
   * Forgets every problem reported: the facts the checks read beyond the module moved, so a
   * problem of an unchanged file version may be new again (it went away and came back).
   */
  forget(): void {
    this.#files.clear();
  }
}

/**
 * Awaits a native `transformAsync` of `compiled`, the code the compiler read (`source` is what
 * Vite gave the hook), and reports its diagnostics: an error is raised through the context, a
 * warning goes to `warn`.
 */
export async function nativeTransform<T extends { diagnostics?: Diagnostic[] }>(
  ctx: Context,
  compile: Promise<T>,
  compiled: string,
  source: string,
  report: ReportOptions = { id: '' },
): Promise<T> {
  const locate = locator(compiled, source, report.map);
  let result: T;
  try {
    result = await compile;
  } catch (error) {
    const diagnostic = (error as { diagnostics?: Diagnostic[] } | null)?.diagnostics?.[0];
    const loc = diagnostic && locate(diagnostic);
    if (diagnostic && loc) {
      const raised = error as Rolldown.RolldownError & { frame?: string };
      raised.message = describe(diagnostic);
      raised.id = report.id || undefined;
      raised.loc = { file: report.id || undefined, ...loc };
      raised.frame = codeFrame(source, loc);
      ctx.error(raised);
    }
    throw error;
  }
  for (const diagnostic of result.diagnostics ?? []) {
    if (report.reported && !report.reported.first(report.id, source, diagnostic)) continue;
    const loc = locate(diagnostic);
    const message = describe(diagnostic);
    if (!loc) {
      ctx.warn({ message, code: diagnostic.code });
    } else if (report.inlineLocation) {
      ctx.warn({
        message: `${message}\n  at ${report.id}:${loc.line}:${loc.column + 1}\n${codeFrame(source, loc)}`,
        code: diagnostic.code,
      });
    } else {
      ctx.warn({
        message,
        code: diagnostic.code,
        id: report.id || undefined,
        loc: { file: report.id || undefined, ...loc },
        frame: codeFrame(source, loc),
      } as Rolldown.RollupLog);
    }
  }
  return result;
}

/** The message with the rule or error id and, when it has one, the first fix's message. */
function describe(diagnostic: Diagnostic): string {
  const fix = diagnostic.suggestions?.[0]?.message;
  return `${diagnostic.message} (${diagnostic.code})${fix ? `\n  Fix: ${fix}` : ''}`;
}

/**
 * A diagnostic's line (1-based) and column (0-based) in `source`: its own when the compiler read
 * `source`, mapped back through `map` when an earlier step rewrote it, none when neither.
 */
function locator(compiled: string, source: string, map: ReportOptions['map']) {
  let trace: TraceMap | null | undefined;
  return (diagnostic: Diagnostic): Location | null => {
    if (compiled === source) return { line: diagnostic.line, column: diagnostic.column };
    if (trace === undefined) {
      const raw = map?.() ?? null;
      trace = raw ? new TraceMap(raw as ConstructorParameters<typeof TraceMap>[0]) : null;
    }
    if (!trace) return null;
    const original = originalPositionFor(trace, {
      line: diagnostic.line,
      column: diagnostic.column,
    });
    return original.line == null ? null : { line: original.line, column: original.column };
  };
}

/** Two lines either side of `loc`, a caret under its column. */
export function codeFrame(source: string, loc: Location): string {
  const lines = source.split(/\r\n|\r|\n/);
  const first = Math.max(1, loc.line - 2);
  const last = Math.min(lines.length, loc.line + 2);
  const width = String(last).length;
  const out: string[] = [];
  for (let line = first; line <= last; line++) {
    const text = lines[line - 1];
    out.push(`${line === loc.line ? '>' : ' '} ${String(line).padStart(width)} | ${text}`);
    if (line === loc.line) {
      out.push(`  ${' '.repeat(width)} | ${' '.repeat(loc.column)}^`);
    }
  }
  return out.join('\n');
}
