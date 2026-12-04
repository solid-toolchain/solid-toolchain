// Runs inside VS Code (see run.mjs) on the scratch project run.mjs writes, with the built-in
// TypeScript extension running too. Every check goes through the VS Code API (the diagnostics
// collection, the hover, code action and inlay hint providers the language client registered),
// so it covers activation, the binary, the document selector and the settings together.
const assert = require("node:assert/strict");
const vscode = require("vscode");

const TIMEOUT_MS = 60_000;

let failed = 0;
function check(label, ok, detail) {
  if (ok) console.log(`pass ${label}`);
  else {
    failed++;
    console.log(`FAIL ${label}\n${typeof detail === "string" ? detail : JSON.stringify(detail, null, 2)}`);
  }
}

async function waitFor(probe, timeout = TIMEOUT_MS) {
  const start = Date.now();
  for (;;) {
    const value = await probe();
    if (value || Date.now() - start > timeout) return value;
    await new Promise(resolve => setTimeout(resolve, 100));
  }
}

const file = name => vscode.Uri.joinPath(vscode.workspace.workspaceFolders[0].uri, name);
/** The Solid diagnostics of a file, as `code@line:character`. */
const solid = uri =>
  vscode.languages
    .getDiagnostics(uri)
    .filter(item => item.source === "solid")
    .map(item => `${typeof item.code === "object" ? item.code.value : item.code}@${item.range.start.line}:${item.range.start.character}`);
const hoverText = hovers =>
  (hovers ?? []).flatMap(hover => hover.contents.map(part => (typeof part === "string" ? part : part.value))).join("\n");

async function run() {
  const app = file("src/App.tsx");
  const list = file("src/List.tsx");
  const state = file("src/state.ts");

  // 1. Activation and the first diagnostics, with the declaration as related information.
  const appDocument = await vscode.workspace.openTextDocument(app);
  await vscode.window.showTextDocument(appDocument);
  const found = await waitFor(() => solid(app).length > 0 && solid(app));
  check("no-accessor-as-prop reported", JSON.stringify(found) === JSON.stringify(["solid/no-accessor-as-prop@2:45"]), found);
  const [diagnostic] = vscode.languages.getDiagnostics(app).filter(item => item.source === "solid");
  const related = diagnostic?.relatedInformation?.[0];
  check(
    "related information points at the export",
    related && related.location.uri.path.endsWith("/src/state.ts") && related.location.range.start.line === 1,
    related
  );

  // 2. Hover: the expression's facts and the binding's kind (beside TypeScript's hover).
  const line = appDocument.lineAt(2).text;
  const signal = hoverText(
    await vscode.commands.executeCommand("vscode.executeHoverProvider", app, new vscode.Position(2, line.indexOf("total()") + 1))
  );
  check("hover: reactive child, effect", signal.includes("**reactive**") && signal.includes("Evaluation: `Effect`"), signal);
  check("hover: signal through a re-export", signal.includes("`total`: **signal**") && signal.includes("through `./index.ts`"), signal);
  const attribute = hoverText(
    await vscode.commands.executeCommand("vscode.executeHoverProvider", app, new vscode.Position(2, line.indexOf("props.kind") + 7))
  );
  check("hover: class attribute reads props.kind", attribute.includes("`props.kind` (member)"), attribute);

  // 3. A quick fix applied through VS Code clears its diagnostic.
  const listDocument = await vscode.workspace.openTextDocument(list);
  await vscode.window.showTextDocument(listDocument);
  const before = await waitFor(() => solid(list).length === 2 && solid(list));
  check("two prefer-for", Boolean(before), solid(list));
  const target = vscode.languages.getDiagnostics(list).find(item => item.source === "solid");
  const actions = await vscode.commands.executeCommand(
    "vscode.executeCodeActionProvider",
    list,
    target.range,
    vscode.CodeActionKind.QuickFix.value
  );
  // TypeScript's quick fixes come too; Solid's are the rule's suggestion and "Fix all".
  const titles = (actions ?? []).map(action => action.title);
  const quick = (actions ?? []).find(action => action.title === "Render the list with <For>");
  const all = (actions ?? []).find(action => action.title === "Fix all `solid/prefer-for` problems in this file");
  check("quick fix and fix all offered", quick && all, titles);
  check("applyEdit quick fix", quick && (await vscode.workspace.applyEdit(quick.edit)));
  const one = await waitFor(() => solid(list).length === 1 && solid(list));
  check("one prefer-for left", Boolean(one), solid(list));
  check("the fix wrote <For>", listDocument.getText().includes("<For each={Array.from(props.items)}>"), listDocument.getText());
  const fixAll = await vscode.commands.executeCommand(
    "vscode.executeCodeActionProvider",
    list,
    new vscode.Range(0, 0, 0, 0),
    "source.fixAll.solid",
    // Resolved: the server computes a "fix all" edit when it is chosen (`codeAction/resolve`).
    1
  );
  check("source.fixAll.solid offered", fixAll?.length === 1, (fixAll ?? []).map(action => action.title));
  if (fixAll?.length) await vscode.workspace.applyEdit(fixAll[0].edit);
  const none = await waitFor(() => solid(list).length === 0);
  check("fix all clears the rest", none, solid(list));

  // 4. A cross-file update: the export stops being a signal, App.tsx's diagnostic goes.
  const stateDocument = await vscode.workspace.openTextDocument(state);
  const edit = new vscode.WorkspaceEdit();
  edit.replace(state, new vscode.Range(0, 0, stateDocument.lineCount, 0), "export const count = 1;\n");
  check("applyEdit state.ts", await vscode.workspace.applyEdit(edit));
  const cleared = await waitFor(() => solid(app).length === 0);
  check("cross-file: App.tsx cleared", cleared, solid(app));

  // 5. Rename: a `.tsx` file's is TypeScript's (the client never asks solid-lsp), a `.tsrx`
  // binding a shorthand attribute reads is solid-lsp's, written out as TSRX.
  // The `props` of `List(props)`: past the `import { For }` the fixes added.
  const signature = listDocument.getText().indexOf("List(props") + "List(".length;
  const tsx = await vscode.commands.executeCommand("vscode.executeDocumentRenameProvider", list, listDocument.positionAt(signature), "properties");
  const tsxEdits = (tsx?.entries() ?? []).flatMap(([uri, edits]) => edits.map(edit => `${uri.path.split("/").pop()}:${edit.range.start.line}:${edit.newText}`));
  check("rename in .tsx: TypeScript's", tsxEdits.length > 1 && tsxEdits.every(edit => edit.startsWith("List.tsx:") && edit.endsWith(":properties")), tsxEdits);
  const view = file("src/View.tsrx");
  await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(view));
  const tsrx = await waitFor(async () =>
    vscode.commands.executeCommand("vscode.executeDocumentRenameProvider", view, new vscode.Position(2, 10), "label").then(
      found => found?.size && found,
      () => undefined
    )
  );
  const tsrxEdits = (tsrx?.entries() ?? []).flatMap(([, edits]) => edits.map(edit => `${edit.range.start.line}:${edit.range.start.character}=${edit.newText}`));
  check("rename in .tsrx: solid-lsp writes the shorthand out", JSON.stringify(tsrxEdits.sort()) === JSON.stringify(["1:8=label", "2:9=title={label}"]), tsrxEdits);

  // 6. Settings: inlay hints on, a rule off.
  await vscode.workspace.getConfiguration("solid").update("inlayHints.reactivity", true, vscode.ConfigurationTarget.Global);
  const hints = await waitFor(async () => {
    const found = await vscode.commands.executeCommand("vscode.executeInlayHintProvider", app, new vscode.Range(0, 0, 5, 0));
    return found?.length && found;
  });
  const labels = (hints || []).map(hint => (typeof hint.label === "string" ? hint.label : hint.label.map(part => part.value).join("")));
  check("inlay hints after enabling", labels.includes("effect"), labels);
  await vscode.workspace.getConfiguration("solid").update("rules", { "solid/prefer-for": "off" }, vscode.ConfigurationTarget.Global);
  const edit2 = new vscode.WorkspaceEdit();
  edit2.insert(list, new vscode.Position(0, 0), "const x = <ul>{props.a.map((a) => <li>{a}</li>)}</ul>;\n");
  await vscode.workspace.applyEdit(edit2);
  await new Promise(resolve => setTimeout(resolve, 1000));
  check("a rule turned off in settings", solid(list).length === 0, solid(list));

  assert.equal(failed, 0, `${failed} check(s) failed`);
}

module.exports = { run };
