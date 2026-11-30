// The compiler's diagnostics in Vite (fork addition). A native compile error is raised through
// the plugin context, so Vite positions it (`loc`, a code frame) when the compiler read the
// module as Vite gave it; the compiler's stable `code` and its `diagnostics` (with their fix
// suggestions) stay on the error for the overlay and tools to read. The compiler's warnings
// become Vite warnings.
import type { Diagnostic } from '@yumemi-thomas/solid-toolchain-compiler';
import type { Rolldown } from 'vite';

type Context = Pick<Rolldown.TransformPluginContext, 'error' | 'warn'>;

/**
 * Awaits a native `transformAsync` of `compiled`, the code the compiler read (`source` is what
 * Vite gave the hook: positions are only meaningful when they are the same text).
 */
export async function nativeTransform<T extends { diagnostics?: Diagnostic[] }>(
  ctx: Context,
  compile: Promise<T>,
  compiled: string,
  source: string,
): Promise<T> {
  const positioned = compiled === source;
  let result: T;
  try {
    result = await compile;
  } catch (error) {
    const diagnostic = (error as { diagnostics?: Diagnostic[] } | null)?.diagnostics?.[0];
    if (diagnostic && positioned) {
      ctx.error(error as Rolldown.RolldownError, diagnostic.start);
    }
    throw error;
  }
  for (const diagnostic of result.diagnostics ?? []) {
    const warning = { message: diagnostic.message, code: diagnostic.code };
    if (positioned) ctx.warn(warning, diagnostic.start);
    else ctx.warn(warning);
  }
  return result;
}
