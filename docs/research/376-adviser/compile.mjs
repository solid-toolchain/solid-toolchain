import { transformSync } from "@babel/core";
import solid from "@solidjs/babel-plugin";
import { readFileSync, writeFileSync } from "node:fs";
const [src, out] = process.argv.slice(2);
const code = readFileSync(src, "utf8");
for (const [generate, file] of [["ssr", "server"], ["dom", "client"]]) {
  const r = transformSync(code, { filename: src, babelrc: false, configFile: false,
    plugins: [[solid, { generate, hydratable: true, moduleName: "@solidjs/web" }]] });
  writeFileSync(`${out}.${file}.mjs`, r.code);
}
