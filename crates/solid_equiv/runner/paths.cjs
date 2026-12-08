"use strict";
// Where the runner finds its Node dependencies: packages/compiler's devDependencies (esbuild,
// jsdom, solid-js, @solidjs/web), installed by `pnpm install` at the repository root.

const path = require("path");
const { createRequire } = require("module");

const repoDir = path.resolve(__dirname, "../../..");
const compilerDir = path.join(repoDir, "packages/compiler");
const requireFromCompiler = createRequire(path.join(compilerDir, "package.json"));

// esbuild's service is a Go process that inherits this environment when it starts (on the first
// build): without a limit it runs on every core, and every runner (and every worker of a run)
// starts its own. Two cores each, unless the caller chose (`GOMAXPROCS` set).
if (!process.env.GOMAXPROCS) process.env.GOMAXPROCS = "2";

module.exports = { repoDir, compilerDir, requireFromCompiler };
