// Runs inside VS Code (see run.mjs), on the staged `app` fixture of packages/tsrx-mapper, with
// TypeScript 7.1 as the TypeScript 7 extension's server. Every check goes through the VS Code API
// (the providers the language client registered, the diagnostics collection), so it covers
// activation, the `tsrx` language, `registerContentMappers` and the server's dynamic
// registrations together. Positions are 0-based; the golden's are 1-based.
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const vscode = require("vscode");

const TIMEOUT_MS = 120_000;

let failed = 0;
function check(label, ok, detail) {
  if (ok) console.log(`pass ${label}`);
  else {
    failed++;
    console.log(`FAIL ${label}\n${typeof detail === "string" ? detail : JSON.stringify(detail, null, 2)}`);
  }
}

/** Polls `probe` until it returns a truthy value or `TIMEOUT_MS` passes; returns the last value. */
async function waitFor(probe, timeout = TIMEOUT_MS) {
  const start = Date.now();
  for (;;) {
    const value = await probe();
    if (value || Date.now() - start > timeout) return value;
    await new Promise(resolve => setTimeout(resolve, 250));
  }
}

const root = () => vscode.workspace.workspaceFolders[0].uri;
const file = name => vscode.Uri.joinPath(root(), name);
const relative = uri => path.relative(root().fsPath, uri.fsPath).split(path.sep).join("/");

/** Error diagnostics of `uri` as golden lines (as test/lsp.mjs in packages/tsrx-mapper). */
function golden(name) {
  return vscode.languages
    .getDiagnostics(file(name))
    .filter(item => item.severity === vscode.DiagnosticSeverity.Error)
    .map(item => {
      const value = typeof item.code === "object" ? item.code.value : item.code;
      const code = item.source === "ts" ? `TS${value}` : `${item.source}${value}`;
      const { line, character } = item.range.start;
      return `${name}(${line + 1},${character + 1}): error ${code}: ${item.message.split("\n")[0]}`;
    })
    .sort();
}

const position = (line, character) => new vscode.Position(line, character);
const location = item => {
  const uri = item.targetUri ?? item.uri;
  const range = item.targetSelectionRange ?? item.targetRange ?? item.range;
  return `${relative(uri)}:${range.start.line}:${range.start.character}-${range.end.line}:${range.end.character}`;
};
const hoverText = hovers =>
  (hovers ?? [])
    .flatMap(hover => hover.contents)
    .map(content => (typeof content === "string" ? content : content.value))
    .join("\n");

async function run() {
  const fixture = process.env.TSRX_FIXTURE;
  const loop = "src/Loop.tsrx";
  const names = ["src/Badge.tsrx", loop, "src/Rows.tsrx", "src/index.ts"];

  const self = vscode.extensions.getExtension("yumemi-thomas.vscode-tsrx");
  const ts7 = vscode.extensions.getExtension("TypeScriptTeam.native-preview");
  check("TypeScript 7 extension installed", Boolean(ts7), "TypeScriptTeam.native-preview missing");
  check(`TypeScript 7 extension version ${ts7?.packageJSON.version}`, true);

  // The `.tsrx` files first, alone: nothing but this extension starts the TypeScript 7 extension
  // (it activates on TypeScript and JavaScript documents) or tells its server about `.tsrx`
  // before a project is loaded.
  const documents = {};
  const show = async name => {
    documents[name] = await vscode.workspace.openTextDocument(file(name));
    await vscode.window.showTextDocument(documents[name], { preview: false });
  };
  for (const name of names.filter(name => name.endsWith(".tsrx"))) await show(name);
  check("Loop.tsrx has languageId tsrx", documents[loop].languageId === "tsrx", documents[loop].languageId);
  await waitFor(() => self?.isActive, 30_000);
  check("vscode-tsrx activated", Boolean(self?.isActive));
  check(
    "TypeScript 7 extension activated with registerContentMappers",
    Boolean(ts7?.isActive && typeof ts7.exports?.registerContentMappers === "function")
  );

  // 1. Diagnostics equal the CLI golden, per file: the `.tsrx` files before any `.ts` file is open.
  const expected = readFileSync(path.join(fixture, "expected.txt"), "utf8")
    .split("\n")
    .filter(line => /^\S.*\(\d+,\d+\): error /.test(line));
  const diagnostics = async name => {
    const want = expected.filter(line => line.startsWith(`${name}(`)).sort();
    const got = await waitFor(() => {
      const lines = golden(name);
      return JSON.stringify(lines) === JSON.stringify(want) && lines;
    });
    check(`${name} diagnostics equal the golden`, Boolean(got), { expected: want, actual: golden(name) });
  };
  for (const name of names.filter(name => name.endsWith(".tsrx"))) await diagnostics(name);
  await show("src/index.ts");
  await diagnostics("src/index.ts");

  // 2. Features at known positions (the same as packages/tsrx-mapper/test/lsp.mjs).
  const loopUri = file(loop);
  // Line 10: `      <p>{props.total.toUpperCase()}</p>`.
  const total = hoverText(await vscode.commands.executeCommand("vscode.executeHoverProvider", loopUri, position(9, 17)));
  check("hover props.total", total.includes("(property) total: number"), total);
  // Line 6: `    @for (const item of props.total) {`.
  for (const character of [4, 5, 6, 7]) {
    const keyword = hoverText(
      await vscode.commands.executeCommand("vscode.executeHoverProvider", loopUri, position(5, character))
    );
    check(`hover @for (col ${character})`, keyword.includes("function For<"), keyword);
  }
  const definition = async (uri, at) =>
    ((await vscode.commands.executeCommand("vscode.executeDefinitionProvider", uri, at)) ?? []).map(location);
  const props = await definition(loopUri, position(9, 11));
  check("definition props → parameter", props.join() === `${loop}:3:21-3:26`, props);
  const forDefinition = await definition(loopUri, position(5, 5));
  check(
    "definition @for → solid-js For",
    forDefinition.length > 0 && forDefinition.every(target => target.includes("solid-js")),
    forDefinition
  );
  // index.ts line 4: `export const rows = Rows({ rows: ["a", "b"] });`.
  const rows = await definition(file("src/index.ts"), position(3, 21));
  check("definition .ts → .tsrx export", rows.join() === "src/Rows.tsrx:1:16-1:20", rows);
  const completion = await vscode.commands.executeCommand(
    "vscode.executeCompletionItemProvider",
    loopUri,
    position(9, 16)
  );
  const labels = (completion?.items ?? []).map(item => (typeof item.label === "string" ? item.label : item.label.label));
  check("completion props.", labels.includes("total"), labels.slice(0, 50));
  const references = ((await vscode.commands.executeCommand("vscode.executeReferenceProvider", loopUri, position(3, 30))) ?? [])
    .map(location)
    .sort();
  check(
    "references total",
    JSON.stringify(references) ===
      JSON.stringify([`${loop}:3:30-3:35`, `${loop}:5:30-5:35`, `${loop}:8:15-8:20`, `${loop}:9:16-9:21`]),
    references
  );
  const rename = await vscode.commands.executeCommand("vscode.executeDocumentRenameProvider", loopUri, position(5, 16), "entry");
  const edits = (rename?.entries() ?? [])
    .flatMap(([uri, list]) => list.map(({ range: { start }, newText }) => `${relative(uri)}:${start.line}:${start.character}=${newText}`))
    .sort();
  check("rename item", JSON.stringify(edits) === JSON.stringify([`${loop}:5:16=entry`, `${loop}:6:11=entry`]), edits);

  // 3. An edit (applied and saved) re-checks: TS2339 goes, the rest stays.
  const before = golden(loop);
  const text = documents[loop].getText();
  const from = text.indexOf("props.total.toUpperCase()");
  const edit = new vscode.WorkspaceEdit();
  edit.replace(
    loopUri,
    new vscode.Range(documents[loop].positionAt(from), documents[loop].positionAt(from + "props.total.toUpperCase()".length)),
    "props.total.toFixed()"
  );
  check("applyEdit", await vscode.workspace.applyEdit(edit));
  check("save", await documents[loop].save());
  const want = before.filter(line => !line.includes("TS2339"));
  const after = await waitFor(() => {
    const lines = golden(loop);
    return JSON.stringify(lines) === JSON.stringify(want) && lines;
  });
  check("edit re-checks: TS2339 gone, the rest unchanged", before.some(line => line.includes("TS2339")) && Boolean(after), {
    before,
    after: golden(loop),
  });

  assert.equal(failed, 0, `${failed} check(s) failed`);
}

module.exports = { run };
