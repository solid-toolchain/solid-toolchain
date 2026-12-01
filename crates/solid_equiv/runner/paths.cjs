"use strict";
// Where the runner finds its Node dependencies: packages/compiler's devDependencies (esbuild,
// jsdom, solid-js, @solidjs/web), installed by `pnpm install` at the repository root.

const path = require("path");
const { createRequire } = require("module");

const repoDir = path.resolve(__dirname, "../../..");
const compilerDir = path.join(repoDir, "packages/compiler");
const requireFromCompiler = createRequire(path.join(compilerDir, "package.json"));

module.exports = { repoDir, compilerDir, requireFromCompiler };
