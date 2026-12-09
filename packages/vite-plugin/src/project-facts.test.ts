// `projectRoot` (fork addition): the lint rules read the project's own files from Vite's
// resolved root, as `solid-check` reads its root's (its manifests, stylesheets, pages, images,
// modules: the compiler's root facts), and a file event under it reads them again where the
// file may move them (`projectFileChanged`, from `watchChange`).
import { writeFileSync } from 'node:fs';
import path from 'node:path';
import { stripVTControlCharacters } from 'node:util';
import { createLogger, createServer, type Logger } from 'vite';
import { afterEach, describe, expect, it } from 'vitest';
import { createProject } from '../test/fork-harness.js';
import solidPlugin from './index.js';

const RULE = 'solid/no-boolean-enumerated-attribute';
// The element carries the class the fixtures' stylesheets select: a rule for a class no element
// carries matches nothing and decides no drag (review lane-a F3).
const APP = `// @ts-nocheck
export function D() { return <div class="x" draggable>Move</div>; }
`;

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
      { 'package.json': '{ "name": "app" }\n', 'src/App.jsx': APP, 'src/app.css': '.x { color: red; }\n' },
      async (server) => {
        await server.environments.client.transformRequest('/src/App.jsx');
      },
    );
    expect(warnings).toHaveLength(1);
    expect(warnings[0]).toContain('App.jsx:2:');
  });

  it('is silent where the root says a press may not reach the element', async () => {
    const warnings = await dev(
      {
        'package.json': '{ "name": "app" }\n',
        'src/App.jsx': APP,
        'src/app.css': '.x { pointer-events: none; }\n',
      },
      async (server) => {
        await server.environments.client.transformRequest('/src/App.jsx');
      },
    );
    expect(warnings).toEqual([]);
  });

  it('reads the root again when a stylesheet changes', async () => {
    const warnings = await dev(
      {
        'package.json': '{ "name": "app" }\n',
        'src/App.jsx': APP,
        'src/app.css': '.x { pointer-events: none; }\n',
      },
      async (server, root) => {
        await server.environments.client.transformRequest('/src/App.jsx');
        const css = path.join(root, 'src/app.css');
        writeFileSync(css, '.x { color: red; }\n');
        await changed(server, css, 'update');
        await requested(server);
      },
    );
    expect(warnings).toHaveLength(1);
  });

  it('reads the root again when a module starts or stops giving a style', async () => {
    const warnings = await dev(
      {
        'package.json': '{ "name": "app" }\n',
        'src/App.jsx': APP,
        'src/util.js': "export const hide = (el) => { el.style.pointerEvents = 'none'; };\n",
      },
      async (server, root) => {
        await server.environments.client.transformRequest('/src/App.jsx');
        const util = path.join(root, 'src/util.js');
        writeFileSync(util, 'export const hide = () => {};\n');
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
      {
        'package.json': '{ "name": "app" }\n',
        'src/App.jsx': APP,
        'src/app.css': '.x { pointer-events: none; }\n',
      },
      async (server, root) => {
        await requested(server);
        const mod = server.environments.client.moduleGraph.getModuleById(path.join(root, 'src/App.jsx'));
        before = mod?.transformResult?.code ?? '';
        expect(before).not.toBe('');
        const css = path.join(root, 'src/app.css');
        writeFileSync(css, '.x { color: red; }\n');
        await changed(server, css, 'update');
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
      { 'package.json': '{ "name": "app" }\n', 'src/App.jsx': APP, 'src/app.css': '.x { color: red; }\n' },
      async (server, root) => {
        await requested(server);
        const css = path.join(root, 'src/app.css');
        writeFileSync(css, '.x { pointer-events: none; }\n');
        await changed(server, css, 'update');
        writeFileSync(css, '.x { color: blue; }\n');
        await changed(server, css, 'update');
        await requested(server);
      },
    );
    expect(warnings).toHaveLength(2);
  });

  it('leaves the modules alone when an edit moves no fact', async () => {
    const warnings = await dev(
      {
        'package.json': '{ "name": "app" }\n',
        'src/App.jsx': APP,
        'src/app.css': '.x { color: red; }\n',
        'src/notes.txt': 'a\n',
      },
      async (server, root) => {
        await requested(server);
        const mod = server.environments.client.moduleGraph.getModuleById(path.join(root, 'src/App.jsx'));
        const kept = mod?.transformResult;
        const notes = path.join(root, 'src/notes.txt');
        writeFileSync(notes, 'b\n');
        await changed(server, notes, 'update');
        expect(mod?.transformResult).toBe(kept);
      },
    );
    expect(warnings).toHaveLength(1);
  });
});
