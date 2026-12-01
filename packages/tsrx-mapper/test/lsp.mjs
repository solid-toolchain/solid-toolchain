// The editor path: TypeScript 7.1's language server (tsgo, `tsc --lsp --stdio`) with this
// package as the `.tsrx` content mapper, driven over stdio the way the TypeScript 7 VS Code
// extension drives it (initializationOptions.runExternalCode, custom/setContentMapperContributions
// for `.tsrx`, `languageId: "tsrx"` documents, pull diagnostics).
//
// 1. Every fixture: each file's pulled error diagnostics equal its lines in expected.txt (the
//    CLI golden), at the same .tsrx line and column, with the same code and first message line.
//    One known difference: after a mapper diagnostic the CLI reports no semantic errors in the
//    whole program (as tsc after a syntax error); the server reports them per file, in the file
//    with the mapper diagnostic too when the mapper served the editor recovery (`LSP_EXTRA`).
//    No file has a deprecation hint: the projection's helpers are not deprecated (a dynamic tag
//    `<{expr}>` no longer goes through `Dynamic`, deprecated in @solidjs/web 2.0.4).
// 2. `app`: hover, definition, completion, references and rename at known .tsrx positions,
//    across a .ts → .tsrx import, on a construct keyword (`@for`, an atom), and a re-check after
//    an edit. Positions below are 0-based (LSP); the golden's are 1-based.
// 3. `recovery`: files the compiler rejects keep their types (the mapper serves the parser's
//    editor recovery with the compiler's error): hover, completion and definition in them and
//    across a .ts → .tsrx import.
//
//   pnpm run build && node test/lsp.mjs
import { spawn } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { packageDir, stage, tsgoBin, tsgoVersion, tsrsBin, tsrsVersion } from "./tsrs.mjs";

// The server under test: TypeScript 7.1 (`tsgo`, the default) or tsrs (`LSP_SERVER=tsrs`).
const SERVER = process.env.LSP_SERVER ?? "tsgo";
const serverBin = () => (SERVER === "tsrs" ? tsrsBin() : tsgoBin());

const TIMEOUT_MS = 60_000;

/** Diagnostics the server reports and the CLI does not (see the header). */
const LSP_EXTRA = {
  "parse-error": [
    `src/index.ts(1,10): error TS2305: Module '"./Broken.tsrx"' has no exported member 'Broken'.`,
  ],
  recovery: [
    // The recovered `Card` keeps its props.
    `src/index.ts(6,40): error TS2322: Type 'string' is not assignable to type 'number'.`,
    // TypeScript's own recovery of the authored syntax error (`"member"` read as a member).
    `src/Union.tsrx(2,18): error TS7008: Member '"member"' implicitly has an 'any' type.`,
  ],
};

/** A language server over stdio: `call` (request), `notify`, and the requests it sent us. */
function startServer(cwd) {
  const child = spawn(process.execPath, [serverBin(), "--lsp", "--stdio"], {
    cwd,
    stdio: ["pipe", "pipe", "pipe"],
  });
  let stderr = "";
  child.stderr.on("data", chunk => (stderr += chunk));
  let buffer = Buffer.alloc(0);
  let id = 0;
  const pending = new Map();
  const requests = [];
  const write = message => {
    const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", ...message }));
    child.stdin.write(`Content-Length: ${body.length}\r\n\r\n`);
    child.stdin.write(body);
  };
  child.stdout.on("data", chunk => {
    buffer = Buffer.concat([buffer, chunk]);
    for (;;) {
      const end = buffer.indexOf("\r\n\r\n");
      if (end < 0) return;
      const length = Number(/Content-Length:\s*(\d+)/i.exec(buffer.subarray(0, end).toString())[1]);
      if (buffer.length < end + 4 + length) return;
      const message = JSON.parse(buffer.subarray(end + 4, end + 4 + length).toString());
      buffer = buffer.subarray(end + 4 + length);
      if (message.method && message.id !== undefined) {
        requests.push(message);
        const result =
          message.method === "workspace/configuration" ? message.params.items.map(() => null) : null;
        write({ id: message.id, result });
      } else if (message.id !== undefined) {
        pending.get(message.id)?.(message);
      }
    }
  });
  const exited = new Promise(resolve => child.on("exit", resolve));
  return {
    requests,
    call(method, params) {
      const current = ++id;
      return new Promise((resolve, reject) => {
        const timer = setTimeout(
          () => reject(new Error(`${method}: no answer in ${TIMEOUT_MS} ms\n${stderr}`)),
          TIMEOUT_MS
        );
        pending.set(current, message => {
          clearTimeout(timer);
          if (message.error) reject(new Error(`${method}: ${JSON.stringify(message.error)}`));
          else resolve(message.result);
        });
        write({ id: current, method, ...(params === undefined ? {} : { params }) });
      });
    },
    notify: (method, params) => write({ method, ...(params === undefined ? {} : { params }) }),
    async stop() {
      await this.call("shutdown");
      this.notify("exit");
      const timer = setTimeout(() => child.kill(), 5000);
      await exited;
      clearTimeout(timer);
    },
  };
}

/** An initialized server on the project in `dir`, with `.tsrx` contributed. */
async function session(dir) {
  const server = startServer(dir);
  const root = pathToFileURL(dir).href;
  await server.call("initialize", {
    processId: process.pid,
    rootUri: root,
    workspaceFolders: [{ uri: root, name: path.basename(dir) }],
    capabilities: {
      // Watched files through the client, as in VS Code. Without dynamic registration tsgo
      // 7.1.0-beta watches in-process (ReadDirectoryChangesW on Windows), and on Windows its
      // `shutdown` (which closes that watcher first) intermittently never answers.
      workspace: { configuration: true, didChangeWatchedFiles: { dynamicRegistration: true } },
      textDocument: {
        synchronization: { dynamicRegistration: true },
        diagnostic: {},
        hover: { contentFormat: ["markdown", "plaintext"] },
        completion: { completionItem: {} },
        definition: {},
        references: {},
        rename: {},
      },
    },
    initializationOptions: { runExternalCode: true },
  });
  server.notify("initialized", {});
  await server.call("custom/setContentMapperContributions", {
    contributions: [{ contributorId: "solid-tsrx", extensions: [".tsrx"] }],
    openDocuments: [],
  });
  return server;
}

const uri = (dir, file) => pathToFileURL(path.join(dir, file)).href;
const relative = (dir, fileUri) => path.relative(dir, fileURLToPath(fileUri)).split(path.sep).join("/");

function open(server, dir, file, text = readFileSync(path.join(dir, file), "utf8")) {
  server.notify("textDocument/didOpen", {
    textDocument: {
      uri: uri(dir, file),
      languageId: file.endsWith(".tsrx") ? "tsrx" : "typescript",
      version: 1,
      text,
    },
  });
}

/** Pulled error diagnostics of `file` as golden lines: `file(line,col): error <code>: <first
 * line>`. Suggestions (unused names, deprecations: severity hint) are not in the CLI's output. */
async function pulled(server, dir, file) {
  return golden(file, (await pull(server, dir, file)).items);
}

function pull(server, dir, file) {
  return server.call("textDocument/diagnostic", { textDocument: { uri: uri(dir, file) } });
}

/** Deprecation hints (TS6385 to TS6387, severity hint; tsgo sends no `tags`), as
 * `file(line,col): TS<code>: <message>`. */
async function deprecations(server, dir, file) {
  return (await pull(server, dir, file)).items
    .filter(item => item.source === "ts" && [6385, 6386, 6387].includes(Number(item.code)))
    .map(({ code, message, range: { start } }) => `${file}(${start.line + 1},${start.character + 1}): TS${code}: ${message}`);
}

function golden(file, items) {
  return items
    .filter(item => item.severity === 1)
    .map(item => {
      const code = item.source === "ts" ? `TS${item.code}` : `${item.source}${item.code}`;
      const { line, character } = item.range.start;
      return `${file}(${line + 1},${character + 1}): error ${code}: ${item.message.split("\n")[0]}`;
    })
    .sort();
}

let failed = 0;
function check(label, ok, detail) {
  if (ok) console.log(`pass ${label}`);
  else {
    failed++;
    console.log(`FAIL ${label}${detail === undefined ? "" : `\n${typeof detail === "string" ? detail : JSON.stringify(detail, null, 2)}`}`);
  }
}

async function goldens() {
  const fixtures = path.join(packageDir, "test", "fixtures");
  for (const name of readdirSync(fixtures).sort()) {
    const [dir, cleanup] = stage(path.join(fixtures, name), undefined, "installed");
    const server = await session(dir);
    try {
      const expected = readFileSync(path.join(fixtures, name, "expected.txt"), "utf8")
        .split("\n")
        .filter(line => /^\S.*\(\d+,\d+\): error /.test(line));
      const files = readdirSync(path.join(dir, "src"))
        .filter(file => /\.(tsrx|ts)$/.test(file))
        .map(file => `src/${file}`);
      for (const file of files) open(server, dir, file);
      for (const file of files) {
        const want = [...expected, ...(LSP_EXTRA[name] ?? [])]
          .filter(line => line.startsWith(`${file}(`))
          .sort();
        const got = await pulled(server, dir, file);
        check(`${name}: ${file} diagnostics`, JSON.stringify(got) === JSON.stringify(want), {
          expected: want,
          actual: got,
        });
        const deprecated = await deprecations(server, dir, file);
        check(`${name}: ${file} no deprecation hints`, deprecated.length === 0, deprecated);
      }
    } finally {
      await server.stop();
      cleanup();
    }
  }
}

async function features() {
  const [dir, cleanup] = stage(path.join(packageDir, "test", "fixtures", "app"), undefined, "installed");
  const server = await session(dir);
  try {
    const loop = "src/Loop.tsrx";
    const text = readFileSync(path.join(dir, loop), "utf8");
    open(server, dir, loop, text);
    open(server, dir, "src/index.ts");
    const at = (file, line, character) => ({
      textDocument: { uri: uri(dir, file) },
      position: { line, character },
    });
    const hover = async (...position) =>
      (await server.call("textDocument/hover", at(...position)))?.contents?.value ?? "";
    const locations = async (method, params) =>
      ((await server.call(method, params)) ?? []).map(
        ({ uri: target, range: { start, end } }) =>
          `${relative(dir, target)}:${start.line}:${start.character}-${end.line}:${end.character}`
      );

    // Loop.tsrx line 10: `      <p>{props.total.toUpperCase()}</p>`.
    const total = await hover(loop, 9, 17);
    check("hover props.total", total.includes("(property) total: number"), total);
    // Line 6: `    @for (const item of props.total) {`; every character of `@for` hovers `For`.
    for (const character of [4, 5, 6, 7]) {
      const keyword = await hover(loop, 5, character);
      check(`hover @for (col ${character})`, keyword.includes("function For<"), keyword);
    }
    const props = await locations("textDocument/definition", at(loop, 9, 11));
    check("definition props → parameter", props.join() === `${loop}:3:21-3:26`, props);
    const forDefinition = await locations("textDocument/definition", at(loop, 5, 5));
    check(
      "definition @for → solid-js For",
      forDefinition.length > 0 && forDefinition.every(location => location.includes("solid-js")),
      forDefinition
    );
    // index.ts line 4: `export const rows = Rows({ rows: ["a", "b"] });`
    const rows = await locations("textDocument/definition", at("src/index.ts", 3, 21));
    check("definition .ts → .tsrx export", rows.join() === "src/Rows.tsrx:1:16-1:20", rows);
    const completion = await server.call("textDocument/completion", at(loop, 9, 16));
    const labels = (completion?.items ?? completion ?? []).map(item => item.label);
    check("completion props.", labels.includes("total"), labels);
    const references = await locations("textDocument/references", {
      ...at(loop, 3, 30),
      context: { includeDeclaration: true },
    });
    check(
      "references total",
      JSON.stringify(references) ===
        JSON.stringify([`${loop}:3:30-3:35`, `${loop}:5:30-5:35`, `${loop}:8:15-8:20`, `${loop}:9:16-9:21`]),
      references
    );
    const rename = await server.call("textDocument/rename", { ...at(loop, 5, 16), newName: "entry" });
    const edits = Object.entries(rename?.changes ?? {}).flatMap(([target, list]) =>
      list.map(({ range: { start }, newText }) => `${relative(dir, target)}:${start.line}:${start.character}=${newText}`)
    );
    check("rename item", JSON.stringify(edits.sort()) === JSON.stringify([`${loop}:5:16=entry`, `${loop}:6:11=entry`]), edits);

    const before = await pulled(server, dir, loop);
    server.notify("textDocument/didChange", {
      textDocument: { uri: uri(dir, loop), version: 2 },
      contentChanges: [{ text: text.replace("props.total.toUpperCase()", "props.total.toFixed()") }],
    });
    const after = await pulled(server, dir, loop);
    check(
      "edit re-checks: TS2339 gone, the rest unchanged",
      before.some(line => line.includes("TS2339")) &&
        JSON.stringify(after) === JSON.stringify(before.filter(line => !line.includes("TS2339"))),
      { before, after }
    );
    // Once the project is loaded, the server asks the editor to send it `.tsrx` documents
    // (dynamic registration; the VS Code extension adds these filters to its selector).
    const registered = () =>
      server.requests.some(request =>
        request.params?.registrations?.some(
          registration =>
            registration.id === "content-mapper-did-open" &&
            registration.registerOptions?.documentSelector?.some(filter => filter.pattern === "**/*.tsrx")
        )
      );
    for (let waited = 0; !registered() && waited < 5000; waited += 50) {
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    check("registers **/*.tsrx document sync", registered(), server.requests.map(request => request.method));
  } finally {
    await server.stop();
    cleanup();
  }
}

async function names() {
  const [dir, cleanup] = stage(path.join(packageDir, "test", "fixtures", "app"), undefined, "installed");
  const server = await session(dir);
  try {
    const file = "src/Names.tsrx";
    open(server, dir, file);
    open(server, dir, "src/Badge.tsrx");
    open(server, dir, "src/index.ts");
    const at = (target, line, character) => ({
      textDocument: { uri: uri(dir, target) },
      position: { line, character },
    });
    const show = ({ uri: target, range: { start, end } }) =>
      `${relative(dir, target)}:${start.line}:${start.character}-${end.line}:${end.character}`;
    const edits = rename =>
      Object.entries(rename?.changes ?? {})
        .flatMap(([target, list]) =>
          list.map(({ range: { start }, newText }) => `${relative(dir, target)}:${start.line}:${start.character}=${newText}`)
        )
        .sort();
    // Line 7: `    <{props.as}>text</{props.as}>`: the closing tag's copy is found and renamed, from
    // either tag and from the prop's declaration (line 4: `... props: { as: string; ...`).
    const as = [`${file}:3:31=tag`, `${file}:6:12=tag`, `${file}:6:29=tag`];
    for (const [line, character] of [[6, 30], [6, 13], [3, 32]]) {
      const rename = await server.call("textDocument/rename", { ...at(file, line, character), newName: "tag" });
      check(`rename props.as at ${line}:${character} (closing tag too)`, JSON.stringify(edits(rename)) === JSON.stringify(as), edits(rename));
    }
    const asReferences = ((await server.call("textDocument/references", { ...at(file, 6, 30), context: { includeDeclaration: true } })) ?? []).map(show).sort();
    check(
      "references props.as (closing tag too)",
      JSON.stringify(asReferences) === JSON.stringify([`${file}:3:31-3:33`, `${file}:6:12-6:14`, `${file}:6:29-6:31`]),
      asReferences
    );
    // Line 5: `  const count = 1;`, read by `<Badge {count} />` (line 8). TypeScript would write
    // `{n}`, so the mapper takes the rename away from it: declined at every occurrence.
    for (const [line, character] of [[4, 9], [7, 12]]) {
      let declined;
      try {
        declined = (await server.call("textDocument/prepareRename", at(file, line, character))) === null;
      } catch (error) {
        declined = /cannot rename/i.test(error.message);
      }
      check(`prepareRename count at ${line}:${character} declined (solid-lsp's)`, declined);
      const rename = await server.call("textDocument/rename", { ...at(file, line, character), newName: "n" }).catch(() => null);
      check(`rename count at ${line}:${character} offers nothing`, edits(rename).length === 0, edits(rename));
    }
    // Finding its references still works, the shorthand once.
    const countReferences = ((await server.call("textDocument/references", { ...at(file, 4, 9), context: { includeDeclaration: true } })) ?? []).map(show).sort();
    check(
      "references count (shorthand once)",
      JSON.stringify(countReferences) === JSON.stringify([`${file}:4:8-4:13`, `${file}:7:12-7:17`]),
      countReferences
    );
    // Renaming Badge's prop `count` (Badge.tsrx line 2) writes nothing into `{count}`: the
    // shorthand's name is an alias, never edited (TypeScript would write `{n}`, rebinding it).
    const prop = await server.call("textDocument/rename", { ...at("src/Badge.tsrx", 1, 49), newName: "n" });
    check(
      "rename Badge's prop count: nothing written into the shorthand",
      edits(prop).length > 0 && !edits(prop).some(edit => edit.startsWith(file)),
      edits(prop)
    );
  } finally {
    await server.stop();
    cleanup();
  }
}

async function recovered() {
  const [dir, cleanup] = stage(path.join(packageDir, "test", "fixtures", "recovery"), undefined, "installed");
  const server = await session(dir);
  try {
    for (const file of ["src/Unclosed.tsrx", "src/Unicode.tsrx", "src/Setup.tsrx", "src/Union.tsrx", "src/index.ts"]) {
      open(server, dir, file);
    }
    const at = (file, line, character) => ({
      textDocument: { uri: uri(dir, file) },
      position: { line, character },
    });
    const hover = async (...position) =>
      (await server.call("textDocument/hover", at(...position)))?.contents?.value ?? "";
    const unclosed = "src/Unclosed.tsrx";
    // Line 4: `  <h1>{props.title}</h1>`, in `Card`, before the unclosed `@if`.
    const title = await hover(unclosed, 3, 13);
    check("recovery: hover props.title", title.includes("(property) title: string"), title);
    const completion = await server.call("textDocument/completion", at(unclosed, 3, 13));
    const labels = (completion?.items ?? completion ?? []).map(item => item.label);
    check("recovery: completion props.", labels.includes("title") && labels.includes("count"), labels);
    // Line 9: `    <Card title="a" count={1} />`, inside the unclosed `@if`.
    const card = await hover(unclosed, 8, 6);
    check("recovery: hover Card in the unclosed @if", card.includes("function Card("), card);
    // index.ts line 6: `export const card = Card({ title: "t", count: "1" });`
    const definition = ((await server.call("textDocument/definition", at("src/index.ts", 5, 21))) ?? []).map(
      ({ uri: target, range: { start } }) => `${relative(dir, target)}:${start.line}:${start.character}`
    );
    check("recovery: definition .ts → recovered .tsrx", definition.join() === `${unclosed}:2:16`, definition);
    // Unicode.tsrx line 3: `  <b>{é}</b>`, before `@if (é {`.
    const mark = await hover("src/Unicode.tsrx", 2, 6);
    check("recovery: hover é after non-ASCII", mark.includes('const é: "✓✓✓"'), mark);
    // Setup.tsrx line 3: `    @if (on) {`, a block with setup statements and no output.
    const on = await hover("src/Setup.tsrx", 2, 10);
    check("recovery: hover the setup-only block's test", on.includes("on: boolean"), on);
    // Union.tsrx line 5: `  <p>{props.user.role}</p>`, the union missing its `|`.
    const role = await hover("src/Union.tsrx", 4, 18);
    check("recovery: hover role (union missing |)", role.includes('role: "admin"'), role);
  } finally {
    await server.stop();
    cleanup();
  }
}

console.log(SERVER === "tsrs" ? `${tsrsVersion()} --lsp` : `tsgo ${tsgoVersion()} --lsp`);
await goldens();
await features();
await names();
await recovered();
process.exit(failed ? 1 : 0);
