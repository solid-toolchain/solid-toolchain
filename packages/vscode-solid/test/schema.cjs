// The contributed settings schema (package.json `contributes.configuration`) under VS Code's own
// JSON validator (vscode-json-languageservice, what the settings editor uses): which values of
// each setting it accepts.
//
//   node test/schema.cjs [path/to/package.json]
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { getLanguageService, TextDocument } = require("vscode-json-languageservice");

const manifest = process.argv[2] ?? path.join(__dirname, "..", "package.json");
const { properties } = JSON.parse(fs.readFileSync(manifest, "utf8")).contributes.configuration;
const schemaUri = "solid://settings-schema";
const service = getLanguageService({});
service.configure({
  validate: true,
  schemas: [{ uri: schemaUri, fileMatch: ["settings.json"], schema: { type: "object", properties } }],
});

let n = 0;
async function problems(settings) {
  const document = TextDocument.create(`file:///${n++}/settings.json`, "json", 1, JSON.stringify(settings));
  const diagnostics = await service.doValidation(document, service.parseJSONDocument(document));
  return diagnostics.map(diagnostic => diagnostic.message);
}

(async () => {
  for (const value of [
    "solid/v2-strict",
    "solid/recommended",
    ["solid/recommended", "solid/v2"],
    ["solid/v2", "solid/recommended"],
    ["solid/v2-strict"],
    [],
  ]) {
    assert.deepEqual(await problems({ "solid.extends": value }), [], JSON.stringify(value));
  }
  for (const value of ["solid/nope", ["solid/v2", "solid/nope"], 2, { preset: "solid/v2" }]) {
    assert.notDeepEqual(await problems({ "solid.extends": value }), [], JSON.stringify(value));
  }

  assert.deepEqual(await problems({ "solid.rules": { "solid/reactivity": ["warn", {}] } }), []);
  assert.deepEqual(await problems({ "solid.rules": { "solid/reactivity": 2 } }), []);
  assert.notDeepEqual(await problems({ "solid.rules": { "solid/reactivity": "loud" } }), []);
  console.log("ok: schema");
})().catch(error => {
  console.error(error);
  process.exit(1);
});
