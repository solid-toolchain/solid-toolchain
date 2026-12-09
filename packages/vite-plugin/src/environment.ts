import type { RunnableDevEnvironment } from 'vite';

/**
 * Cross-instance-safe stand-in for vite's `isRunnableDevEnvironment`.
 *
 * Vite's helper is an `instanceof RunnableDevEnvironment` check against the
 * class of whichever `vite` module the CALLER imported. When this plugin is
 * consumed through a workspace/`link:` install, its own `vite` import can
 * resolve to a different physical copy than the one running the dev server —
 * and then the `instanceof` is false for every environment, silently standing
 * the SSR/dev middlewares down. The `runner` accessor is the type's defining
 * member (`RunnableDevEnvironment` is exactly "a DevEnvironment with a
 * runner"), so presence-check it instead of trusting class identity.
 */
export function isRunnableEnvironment(
  environment: unknown,
): environment is RunnableDevEnvironment {
  return !!environment && typeof environment === 'object' && 'runner' in environment;
}

export function getEnvironmentConsumer(
  environment: unknown,
  options?: { ssr?: boolean },
): 'client' | 'server' {
  const consumer = (environment as { config?: { consumer?: string } } | undefined)?.config
    ?.consumer;
  if (consumer === 'client' || consumer === 'server') return consumer;
  return options?.ssr ? 'server' : 'client';
}

/**
 * Whether the native compiler's passes are asked for source maps for the output: always in
 * dev (the browser's devtools, Vite's own error positions and the dev SSR stack traces read
 * them), and in a build only when the environment's resolved `build.sourcemap` is on (`true`,
 * `'inline'` or `'hidden'`), or a `rolldownOptions.output.sourcemap` Vite lets through. With
 * it off, Rolldown writes no map, so a map would cost 15–25% of the compile for nothing. The
 * plugin's own readers of a pass's map ask for it regardless: the passes ahead of the JSX
 * compile keep theirs ahead of the native compile (its errors and diagnostics are placed
 * through them) and while JSX locations are on (`preludeMaps` in index.ts). The
 * hook's returned map is then `null`.
 */
export function requestMaps(isBuild: boolean, environment: unknown): boolean {
  if (!isBuild) return true;
  type Output = { sourcemap?: unknown } | undefined;
  type Build = {
    sourcemap?: unknown;
    rolldownOptions?: { output?: Output | Output[] };
    rollupOptions?: { output?: Output | Output[] };
  };
  const build = (environment as { config?: { build?: Build } } | undefined)?.config?.build;
  // No resolved build config to read (not a Vite environment): keep the maps.
  if (!build || build.sourcemap) return true;
  // Vite warns that `output.sourcemap` is unsupported, but spreads it over its own: maps then.
  const outputs = [build.rolldownOptions?.output, build.rollupOptions?.output].flat();
  return outputs.some((output) => !!output?.sourcemap);
}
