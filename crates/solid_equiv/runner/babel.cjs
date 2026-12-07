"use strict";
// The official client compiler, `@solidjs/babel-plugin` (the version `packages/compiler`
// installs), for a harness that runs a probe through both compilers.
//
// Input (stdin): a JSON array of `{ source, hydratable, dev, options }`, each a module compiled
// with `generate: "dom"` (`moduleName` `@solidjs/web`), `options` (optional) any other plugin
// options (`{ effectWrapper: false }`). Output (stdout): a JSON array of the
// outputs, a compile error as code that throws it.

const { requireFromCompiler } = require("./paths.cjs");

const babel = requireFromCompiler("@babel/core");
const plugin = requireFromCompiler("@solidjs/babel-plugin");

async function main() {
  let input = "";
  for await (const chunk of process.stdin) input += chunk;
  const outputs = JSON.parse(input).map(({ source, hydratable, dev, options }) => {
    try {
      return babel.transformSync(source, {
        filename: "probe.tsx",
        babelrc: false,
        configFile: false,
        parserOpts: { plugins: ["jsx", "typescript"] },
        plugins: [[plugin, { generate: "dom", hydratable, dev, moduleName: "@solidjs/web", ...options }]]
      }).code;
    } catch (error) {
      return `throw new Error(${JSON.stringify("compile: " + (error && error.message || String(error)))});`;
    }
  });
  process.stdout.write(JSON.stringify(outputs));
}

main().catch((error) => {
  process.stderr.write(String(error && error.stack || error));
  process.exit(1);
});
