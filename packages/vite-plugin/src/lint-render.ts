// The host render configuration the lint rules read (the compiler's `render` option).

/**
 * What the lint rules read of the project beyond one compile (the compiler's `render` option,
 * the host render configuration): whether a server render exists (`ssr` or `start`; unknown
 * otherwise, since a client app may still load modules on the server), the server runtime
 * (Vite's `ssr.target`), and `resolve.alias` in order, string and RegExp `find`s alike (a
 * RegExp one is read as "a regex alias applies here"; Vite adds `@vite/env` and `@vite/client`
 * ones to every config). Unknown when an entry has a `customResolver` or no string
 * `replacement`.
 */
export function renderOption(
  options: { ssr?: unknown; start?: unknown },
  config: { ssr?: { target?: string }; resolve?: { alias?: unknown } },
): {
  serverRender?: boolean;
  serverRuntime?: string;
  aliases?: { find: string | RegExp; replacement: string }[];
} {
  const render: {
    serverRender?: boolean;
    serverRuntime?: string;
    aliases?: { find: string | RegExp; replacement: string }[];
  } = {};
  if (options.ssr || options.start) {
    render.serverRender = true;
    render.serverRuntime = config.ssr?.target === 'webworker' ? 'webworker' : 'node';
  }
  const alias = config.resolve?.alias;
  if (
    Array.isArray(alias) &&
    alias.every(
      (entry) =>
        (typeof entry?.find === 'string' || entry?.find instanceof RegExp) &&
        typeof entry?.replacement === 'string' &&
        entry?.customResolver == null,
    )
  ) {
    render.aliases = alias.map(({ find, replacement }) => ({ find, replacement }));
  }
  return render;
}
