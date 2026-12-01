// node build-ssr.mjs <outdir>  (SOLID_TOOLCHAIN_OPTIMIZER picks the variant): client + server, then render index.html
import { createBuilder } from 'vite';
import solid from '@solidjs/vite-plugin';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
const out = resolve(process.argv[2]);
const builder = await createBuilder({
  configFile: false, root: process.cwd(), logLevel: 'warn',
  environments: {
    client: { build: { outDir: out + '/client', manifest: true, minify: false, rollupOptions: { input: 'src/entry-client.tsx' } } },
    ssr: { build: { outDir: out + '/server', ssr: true, rollupOptions: { input: 'src/entry-server.tsx' } } },
  },
  plugins: [solid({ ssr: true })],
});
await builder.build(builder.environments.client);
await builder.build(builder.environments.ssr);
const manifest = JSON.parse(readFileSync(out + '/client/.vite/manifest.json', 'utf8'));
const entry = manifest['src/entry-client.tsx'].file;
const { render } = await import(out + '/server/entry-server.js');
const { generateHydrationScript } = await import('@solidjs/web');
const html = `<!doctype html><html><head>${generateHydrationScript()}</head><body><div id="app">${render()}</div><script type="module" src="/${entry}"></script></body></html>`;
writeFileSync(out + '/client/index.html', html);
console.log('server log:', globalThis.__log.join(' | '));
