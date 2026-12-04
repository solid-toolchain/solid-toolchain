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
 * (`solid`, `solid:*`: virtual modules only) has one. Vite can run that hook, though: the
 * entry goes as `{ opaque: true, solidAsk: true }` (`askRender`), which the checks read as
 * keeping Solid's packages in place; a compile whose checks read that says so
 * (`identityRead`), and the plugin asks Vite's resolver for that module alone, compiling it
 * again with the entry opaque when the answer is no (`solid-identity.ts`).
 */
export type LintAlias =
  { find: string | RegExp; replacement: string } | { opaque: true; solidAsk?: true };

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
  if (resolveHooks(config)) {
    render.aliases = [...(render.aliases ?? []), { opaque: true }];
  }
  return render;
}

/** Whether a plugin but Vite's own and this one's has a `resolveId` hook (see `LintAlias`). */
export function resolveHooks(config: {
  plugins?: readonly { name?: string; resolveId?: unknown }[];
}): boolean {
  return !!config.plugins?.some((plugin) => plugin.resolveId != null && !known(plugin.name));
}

/**
 * `render` (`renderOption`'s, for `config`) with the hooks' entry, last, as one the host can
 * ask its resolver about; `undefined` when there is no such entry.
 */
export function askRender(
  render: ReturnType<typeof renderOption>,
  config: { plugins?: readonly { name?: string; resolveId?: unknown }[] },
): ReturnType<typeof renderOption> | undefined {
  const last = render.aliases?.at(-1);
  if (!resolveHooks(config) || !last || !('opaque' in last)) return undefined;
  return {
    ...render,
    aliases: [...render.aliases!.slice(0, -1), { opaque: true, solidAsk: true }],
  };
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
