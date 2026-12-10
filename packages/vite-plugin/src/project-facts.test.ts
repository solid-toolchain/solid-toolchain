// `projectRoot` (fork addition): the lint rules read the project's own files from Vite's
// resolved root, as `solid-check` reads its root's (its manifests, pages, modules: the
// compiler's root facts), and a file event under it reads them again where the file may move
// them (`projectFileChanged`, from `watchChange`).
import { writeFileSync } from 'node:fs';
import path from 'node:path';
import { stripVTControlCharacters } from 'node:util';
import { createLogger, createServer, type Logger } from 'vite';
import { afterEach, describe, expect, it } from 'vitest';
import { createProject } from '../test/fork-harness.js';
import solidPlugin from './index.js';

const RULE = 'solid/no-boolean-enumerated-attribute';
// A field mounted into the page's `#root`: what its `spellcheck` reads is its ancestors', the
// page's and what any module may write on them.
const APP = `// @ts-nocheck
import { render } from '@solidjs/web';
const Field = () => <input spellcheck={false} />;
render(() => <Field />, document.getElementById('root'));
`;
const PAGE = '<!doctype html><body><div id="root"></div></body>\n';
const MARKED = '<!doctype html><body spellcheck="false"><div id="root"></div></body>\n';

let project: ReturnType<typeof createProject> | undefined;
afterEach(() => project?.dispose());

function capture() {
  const warnings: string[] = [];
  const logger: Logger = createLogger('silent');
  logger.warn = (message) => {
    const text = stripVTControlCharacters(message);
    if (text.includes(`(${RULE})`)) warnings.push(text);
  };
  logger.warnOnce = logger.warn;
  return { logger, warnings };
}

async function dev(files: Record<string, string>, run: (server: any, root: string) => Promise<void>) {
  project = createProject('solid-project-facts-', files);
  const { logger, warnings } = capture();
  const server = await createServer({
    configFile: false,
    customLogger: logger,
    root: project.root,
    cacheDir: path.join(project.root, '.vite'),
    appType: 'custom',
    server: { middlewareMode: true, hmr: false, watch: null },
    optimizeDeps: { noDiscovery: true, include: [] },
    plugins: [solidPlugin({ checks: { [RULE]: 'warn' } })],
  });
  try {
    await run(server, project.root);
  } finally {
    await server.close();
  }
  return warnings;
}

/**
 * A file event as Vite's watcher hands it to the plugins. Nothing here invalidates the module
 * graph: the plugin must (a transform computed under the old facts is otherwise served as is).
 */
async function changed(server: any, file: string, event: 'create' | 'update' | 'delete') {
  await server.environments.client.pluginContainer.watchChange(file, { event });
}

/** The module requested again, as the browser does on its next load. */
async function requested(server: any) {
  return server.environments.client.transformRequest('/src/App.jsx');
}

describe('projectRoot', () => {
  it("reads the project's files from Vite's root", async () => {
    const warnings = await dev(
      { 'package.json': '{ "name": "app" }\n', 'index.html': PAGE, 'src/App.jsx': APP },
      async (server) => {
        await server.environments.client.transformRequest('/src/App.jsx');
      },
    );
    expect(warnings).toHaveLength(1);
    expect(warnings[0]).toContain('App.jsx:3:');
  });

  it('is silent where the page marks an ancestor', async () => {
    const warnings = await dev(
      { 'package.json': '{ "name": "app" }\n', 'index.html': MARKED, 'src/App.jsx': APP },
      async (server) => {
        await server.environments.client.transformRequest('/src/App.jsx');
      },
    );
    expect(warnings).toEqual([]);
  });

  it('reads the root again when a page changes', async () => {
    const warnings = await dev(
      { 'package.json': '{ "name": "app" }\n', 'index.html': MARKED, 'src/App.jsx': APP },
      async (server, root) => {
        await server.environments.client.transformRequest('/src/App.jsx');
        const page = path.join(root, 'index.html');
        writeFileSync(page, PAGE);
        await changed(server, page, 'update');
        await requested(server);
      },
    );
    expect(warnings).toHaveLength(1);
  });

  it('reads the root again when a module starts or stops writing the mark', async () => {
    const warnings = await dev(
      {
        'package.json': '{ "name": "app" }\n',
        'index.html': PAGE,
        'src/App.jsx': APP,
        'src/util.js': 'export const mark = (el) => { el.spellcheck = false; };\n',
      },
      async (server, root) => {
        await server.environments.client.transformRequest('/src/App.jsx');
        const util = path.join(root, 'src/util.js');
        writeFileSync(util, 'export const mark = () => {};\n');
        await changed(server, util, 'update');
        await requested(server);
      },
    );
    expect(warnings).toHaveLength(1);
  });

  // Review lane-a (b): Vite serves the transform it computed under the old facts until the
  // module graph drops it. The plugin drops it and compiles the module again when the facts
  // move, so the checks run again with no request and no edit of the module itself.
  it('compiles the root\'s modules again when the facts move', async () => {
    let before = '';
    let after = '';
    const warnings = await dev(
      { 'package.json': '{ "name": "app" }\n', 'index.html': MARKED, 'src/App.jsx': APP },
      async (server, root) => {
        await requested(server);
        const mod = server.environments.client.moduleGraph.getModuleById(path.join(root, 'src/App.jsx'));
        before = mod?.transformResult?.code ?? '';
        expect(before).not.toBe('');
        const page = path.join(root, 'index.html');
        writeFileSync(page, PAGE);
        await changed(server, page, 'update');
        // Compiled again, not served from the old transform.
        after = mod?.transformResult?.code ?? '';
        expect(mod?.transformResult).toBeTruthy();
      },
    );
    expect(warnings).toHaveLength(1);
    expect(after).toBe(before);
  });

  it('reports a finding again when the facts move away and back', async () => {
    const warnings = await dev(
      { 'package.json': '{ "name": "app" }\n', 'index.html': PAGE, 'src/App.jsx': APP },
      async (server, root) => {
        await requested(server);
        const page = path.join(root, 'index.html');
        writeFileSync(page, MARKED);
        await changed(server, page, 'update');
        writeFileSync(page, PAGE);
        await changed(server, page, 'update');
        await requested(server);
      },
    );
    expect(warnings).toHaveLength(2);
  });

  // Review 5 FN6: a manifest under the root is one the root's package scan reads (another
  // JSX runtime owns the package it marks), so an edit of it reads the root again.
  it('reads the root again when a nested manifest changes', async () => {
    const warnings = await dev(
      {
        'package.json': '{ "name": "app" }\n',
        'index.html': PAGE,
        'src/App.jsx': APP,
        'src/package.json': '{ "dependencies": { "react": "19.0.0" } }\n',
      },
      async (server, root) => {
        await requested(server);
        const manifest = path.join(root, 'src/package.json');
        writeFileSync(manifest, '{ "dependencies": {} }\n');
        await changed(server, manifest, 'update');
        await requested(server);
      },
    );
    expect(warnings).toHaveLength(1);
  });

  it('leaves the modules alone when an edit moves no fact', async () => {
    const warnings = await dev(
      {
        'package.json': '{ "name": "app" }\n',
        'index.html': PAGE,
        'src/App.jsx': APP,
        'src/app.css': '.x { color: red; }\n',
        'src/notes.txt': 'a\n',
      },
      async (server, root) => {
        await requested(server);
        const mod = server.environments.client.moduleGraph.getModuleById(path.join(root, 'src/App.jsx'));
        const kept = mod?.transformResult;
        for (const name of ['src/notes.txt', 'src/app.css']) {
          const file = path.join(root, name);
          writeFileSync(file, 'b\n');
          await changed(server, file, 'update');
        }
        expect(mod?.transformResult).toBe(kept);
      },
    );
    expect(warnings).toHaveLength(1);
  });
});
