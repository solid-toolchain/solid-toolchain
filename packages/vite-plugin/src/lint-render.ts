// The host render configuration the lint rules read (the compiler's `render` option).

/**
 * What the lint rules read of the project beyond one compile (the compiler's `render` option,
 * the host render configuration): whether a server render exists (`ssr` or `start`; unknown
 * otherwise, since a client app may still load modules on the server), the server runtime
 * (Vite's `ssr.target`), and `resolve.alias` in order, string and RegExp `find`s alike (the
 * checker reads which specifiers a RegExp can match off its source; Vite adds `@vite/env` and
 * `@vite/client` ones to every config). An entry with a `customResolver`, or whose `find` or
 * `replacement` is of another kind, goes as `{ opaque: true }`: it may send any import
 * anywhere, so no import is then proven Solid's. Left out only when there is no resolved
 * `resolve.alias` list at all. A plugin's `resolveId` hook may redirect an import as such an
 * entry does, and the checker sees no hook: one more `{ opaque: true }` goes last when any
 * plugin but Vite's own (`vite:*`, `builtin:*`, `alias`: the list above) and this plugin's
 * (`solid`, `solid:*`: virtual modules only) has one.
 */
export type LintAlias = { find: string | RegExp; replacement: string } | { opaque: true };

export function renderOption(
  options: { ssr?: unknown; start?: unknown },
  config: {
    ssr?: { target?: string };
    resolve?: { alias?: unknown };
    plugins?: readonly { name?: string; resolveId?: unknown }[];
  },
): {
  serverRender?: boolean;
  serverRuntime?: string;
  aliases?: LintAlias[];
} {
  const render: {
    serverRender?: boolean;
    serverRuntime?: string;
    aliases?: LintAlias[];
  } = {};
  if (options.ssr || options.start) {
    render.serverRender = true;
    render.serverRuntime = config.ssr?.target === 'webworker' ? 'webworker' : 'node';
  }
  const alias = config.resolve?.alias;
  if (Array.isArray(alias)) {
    render.aliases = alias.map((entry): LintAlias =>
      (typeof entry?.find === 'string' || entry?.find instanceof RegExp) &&
      typeof entry?.replacement === 'string' &&
      entry?.customResolver == null
        ? { find: entry.find, replacement: entry.replacement }
        : { opaque: true },
    );
  } else if (alias != null) {
    // A list Vite did not resolve (an object, a host calling with a raw config).
    render.aliases = [{ opaque: true }];
  }
  if (config.plugins?.some((plugin) => plugin.resolveId != null && !known(plugin.name))) {
    render.aliases = [...(render.aliases ?? []), { opaque: true }];
  }
  return render;
}

/** Vite's own resolvers (`resolve.alias` is forwarded above) and this plugin's. */
function known(name: string | undefined): boolean {
  return (
    name === 'alias' ||
    name === 'solid' ||
    !!name?.startsWith('vite:') ||
    !!name?.startsWith('builtin:') ||
    !!name?.startsWith('solid:')
  );
}
