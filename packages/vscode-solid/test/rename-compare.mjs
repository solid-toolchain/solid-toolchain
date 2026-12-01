// Rename and references beside TypeScript: at every identifier of a mixed .ts/.tsx/.tsrx project
// (`fixtures/rename`), ask TypeScript 7.1's language server (tsgo, or tsrs with
// `LSP_SERVER=tsrs`, the `.tsrx` content mapper of packages/tsrx-mapper contributed) and
// solid-lsp for `textDocument/prepareRename`, and print who offers the rename. It fails if both
// offer one at the same position (an editor uses whichever it asks first), if solid-lsp answers
// `textDocument/references` (TypeScript's, exactly), or if the edits solid-lsp makes for a
// binding are not at TypeScript's references of it. It then prints solid-lsp's renames and, for
// the gaps neither closes, what TypeScript writes (crates/solid_lsp/README.md, *Rename*).
//
//   cargo build --release -p solid_lsp -p solid_tsrx_mapper
//   (cd ../tsrx-mapper && pnpm install) && node test/rename-compare.mjs
import { spawn } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { stage, tsgoBin, tsrsBin } from "../../tsrx-mapper/test/tsrs.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const repository = path.resolve(here, "..", "..", "..");
const SERVER = process.env.LSP_SERVER ?? "tsgo";
const solidLsp =
  (process.env.SOLID_LSP_BINARY && path.resolve(process.env.SOLID_LSP_BINARY)) ??
  ["target/release/solid-lsp", "target/debug/solid-lsp"]
    .map(candidate => path.join(repository, candidate))
    .find(candidate => existsSync(candidate));
if (!solidLsp) throw new Error("no solid-lsp build: cargo build --release -p solid_lsp");

/** A language server over stdio: `call`, `notify`. */
function start(command, args, cwd, env = {}) {
  const child = spawn(command, args, { cwd, stdio: ["pipe", "pipe", "ignore"], env: { ...process.env, ...env } });
  let buffer = Buffer.alloc(0);
  let id = 0;
  const pending = new Map();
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
        const result = message.method === "workspace/configuration" ? message.params.items.map(() => null) : null;
        write({ id: message.id, result });
      } else if (message.id !== undefined) {
        pending.get(message.id)?.(message);
      }
    }
  });
  const exited = new Promise(resolve => child.on("exit", resolve));
  return {
    call(method, params) {
      const current = ++id;
      return new Promise(resolve => {
        pending.set(current, message => resolve(message.error ? { error: message.error } : { result: message.result }));
        write({ id: current, method, params });
      });
    },
    notify: (method, params) => write({ method, params }),
    async stop() {
      await this.call("shutdown");
      this.notify("exit");
      const timer = setTimeout(() => child.kill(), 5000);
      await exited;
      clearTimeout(timer);
    },
  };
}

const [dir, cleanup] = stage(path.join(here, "fixtures", "rename"), undefined, "installed");
const root = pathToFileURL(dir).href;
const files = readdirSync(path.join(dir, "src")).sort().map(file => `src/${file}`);
const uri = file => pathToFileURL(path.join(dir, file)).href;
const text = file => readFileSync(path.join(dir, file), "utf8");
const relative = target => path.relative(dir, fileURLToPath(target)).split(path.sep).join("/");
const languageId = file =>
  file.endsWith(".tsrx") ? "tsrx" : file.endsWith(".tsx") ? "typescriptreact" : "typescript";

async function initialize(server, typescript) {
  await server.call("initialize", {
    processId: process.pid,
    rootUri: root,
    workspaceFolders: [{ uri: root, name: "rename" }],
    capabilities: {
      workspace: { configuration: true, didChangeWatchedFiles: { dynamicRegistration: true } },
      textDocument: {
        synchronization: { dynamicRegistration: true },
        rename: { prepareSupport: true },
        references: {},
        diagnostic: {},
      },
    },
    initializationOptions: typescript ? { runExternalCode: true } : { types: false },
  });
  server.notify("initialized", {});
  if (typescript) {
    await server.call("custom/setContentMapperContributions", {
      contributions: [{ contributorId: "solid-tsrx", extensions: [".tsrx"] }],
      openDocuments: [],
    });
  }
  for (const file of files) {
    server.notify("textDocument/didOpen", { textDocument: { uri: uri(file), languageId: languageId(file), version: 1, text: text(file) } });
  }
  if (typescript) {
    for (const file of files) await server.call("textDocument/diagnostic", { textDocument: { uri: uri(file) } });
  }
}

const typescript = start(process.execPath, [SERVER === "tsrs" ? tsrsBin() : tsgoBin(), "--lsp", "--stdio"], dir);
const solid = start(solidLsp, [], dir, { SOLID_LSP_NO_BACKGROUND_LOAD: "1" });
await initialize(typescript, true);
await initialize(solid, false);

const offered = answer => {
  const result = answer.result;
  return !answer.error && result != null && (result.start !== undefined || result.range !== undefined || result.defaultBehavior);
};
const position = (source, offset) => {
  const before = source.slice(0, offset).split("\n");
  return { line: before.length - 1, character: before.at(-1).length };
};
const editsOf = edit =>
  Object.entries(edit?.changes ?? {})
    .concat((edit?.documentChanges ?? []).map(change => [change.textDocument.uri, change.edits]))
    .flatMap(([target, list]) =>
      list.map(({ range: { start }, newText }) => `${relative(target)}:${start.line + 1}:${start.character + 1} → ${newText}`)
    )
    .sort();

let failed = 0;
const fail = message => {
  failed++;
  console.log(`FAIL ${message}`);
};
const table = [];
const solidPositions = [];
for (const file of files) {
  const source = text(file);
  const counts = { identifiers: 0, typescript: 0, solid: 0, both: 0, neither: 0 };
  for (const match of source.matchAll(/[A-Za-z_$][\w$]*/g)) {
    counts.identifiers++;
    // The start and the middle of each identifier (a cursor at either edge, and inside).
    for (const offset of new Set([match.index, match.index + (match[0].length >> 1), match.index + match[0].length])) {
      const at = { textDocument: { uri: uri(file) }, position: position(source, offset) };
      const [ts, ours] = await Promise.all([
        typescript.call("textDocument/prepareRename", at),
        solid.call("textDocument/prepareRename", at),
      ]);
      const where = `${file}:${at.position.line + 1}:${at.position.character + 1} \`${match[0]}\``;
      if (offered(ts) && offered(ours)) {
        counts.both++;
        fail(`both servers offer a rename at ${where}`);
      } else if (offered(ours)) {
        counts.solid++;
        solidPositions.push({ where, at, name: match[0] });
      } else if (offered(ts)) {
        counts.typescript++;
      } else {
        counts.neither++;
      }
      const references = await solid.call("textDocument/references", { ...at, context: { includeDeclaration: true } });
      if (!references.error && references.result != null) fail(`solid-lsp answers references at ${where}`);
    }
  }
  table.push({ file, ...counts });
}
console.log(`TypeScript: ${SERVER}; solid-lsp: ${path.relative(repository, solidLsp)}`);
console.table(table);

// What solid-lsp renames, and that TypeScript's references agree with its occurrences.
const seen = new Set();
for (const { where, at, name } of solidPositions) {
  const answer = await solid.call("textDocument/rename", { ...at, newName: `${name}2` });
  const edits = editsOf(answer.result);
  const key = edits.join("|");
  if (seen.has(key)) continue;
  seen.add(key);
  console.log(`\nsolid-lsp renames \`${name}\` (from ${where}):\n  ${edits.join("\n  ")}`);
  const references = (await typescript.call("textDocument/references", { ...at, context: { includeDeclaration: true } })).result ?? [];
  const occurrences = references.map(({ uri: target, range: { start } }) => `${relative(target)}:${start.line + 1}:${start.character + 1}`).sort();
  const edited = edits.map(edit => edit.split(" → ")[0]);
  // A shorthand's edit covers its braces, one column before the identifier.
  const covered = occurrences.every(found => {
    const [file, line, column] = found.split(":");
    return edited.includes(found) || edited.includes(`${file}:${line}:${Number(column) - 1}`);
  });
  if (!covered || occurrences.length !== edits.length) {
    fail(`TypeScript's references of \`${name}\` are not solid-lsp's edits: ${JSON.stringify(occurrences)}`);
  }
}

// The gaps neither server closes: what TypeScript writes.
const gap = async (label, file, needle, delta) => {
  const source = text(file);
  const at = { textDocument: { uri: uri(file) }, position: position(source, source.indexOf(needle) + delta) };
  const answer = await typescript.call("textDocument/rename", { ...at, newName: "renamed" });
  console.log(`\nTypeScript, ${label}:\n  ${editsOf(answer.result).join("\n  ") || "(no edit)"}`);
};
await gap("exported `heading` read by `<h1 {heading} />` (writes `{renamed}`: the attribute too)", "src/View.tsrx", "const heading", 6);
await gap("Button's prop `label`, passed as `<Button {label}>` (the shorthand is not written)", "src/Button.tsx", "label: string", 1);

await typescript.stop();
await solid.stop();
cleanup();
console.log(failed ? `\n${failed} failures` : "\nno position where both servers offer a rename");
process.exit(failed ? 1 : 0);
