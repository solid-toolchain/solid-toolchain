// Re-vendors upstream Solid's compile inputs into conformance/solid/ from a Solid checkout:
//
//   node scripts/sync-conformance.mjs <path-to-solid-checkout> [<git-ref>]
//
// Copies, at <git-ref> (default HEAD) of that checkout:
// - packages/babel-plugin/test/__*_fixtures__/ (every file: sources, expected outputs, options);
// - the files of packages/web/test/ and examples/ that the solid-diff harness compiles
//   (.jsx/.tsx/.tsrx, and .ts/.js/.mts/.mjs that mention "use server", "solid-js" or "lazy(";
//   the same filter as crates/solid_diff/src/inputs.rs).
// They are compile inputs only: nothing here runs Solid's runtime suites. The commit is written to
// conformance/solid/UPSTREAM. Review the diff, then run the gates (README.md, "Upstream sync").

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const [checkout, ref = "HEAD"] = process.argv.slice(2);
if (!checkout) {
  console.error("usage: node scripts/sync-conformance.mjs <path-to-solid-checkout> [<git-ref>]");
  process.exit(2);
}
const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const target = path.join(repo, "conformance/solid");
const git = (...args) => execFileSync("git", ["-C", checkout, ...args], { encoding: "utf8" });
const commit = git("rev-parse", `${ref}^{commit}`).trim();

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "solid-conformance-"));
try {
  const archive = path.join(scratch, "tree.tar");
  execFileSync("git", [
    "-C", checkout, "archive", "-o", archive, commit,
    "LICENSE", "packages/babel-plugin/test", "packages/web/test", "examples"
  ]);
  const tree = path.join(scratch, "tree");
  fs.mkdirSync(tree);
  execFileSync("tar", ["-xf", archive, "-C", tree]);

  const picked = [];
  const fixtures = path.join(tree, "packages/babel-plugin/test");
  for (const entry of fs.readdirSync(fixtures, { withFileTypes: true })) {
    if (entry.isDirectory() && /^__.*_fixtures__$/.test(entry.name)) {
      walkAll(path.join(fixtures, entry.name), picked);
    }
  }
  for (const root of ["packages/web/test", "examples"]) walkInputs(path.join(tree, root), picked);

  fs.rmSync(target, { recursive: true, force: true });
  for (const file of picked) {
    const relative = path.relative(tree, file);
    fs.mkdirSync(path.dirname(path.join(target, relative)), { recursive: true });
    fs.copyFileSync(file, path.join(target, relative));
  }
  fs.copyFileSync(path.join(tree, "LICENSE"), path.join(target, "LICENSE"));
  fs.writeFileSync(path.join(target, "UPSTREAM"), `${commit} ${ref}\n`);
  console.log(`conformance/solid: ${picked.length} files from ${commit}`);
} finally {
  fs.rmSync(scratch, { recursive: true, force: true });
}

function walkAll(dir, out) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const file = path.join(dir, entry.name);
    if (entry.isDirectory()) walkAll(file, out);
    else out.push(file);
  }
}

// crates/solid_diff/src/inputs.rs `walk` + `source_file`.
function walkInputs(dir, out) {
  if (!fs.existsSync(dir)) return;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const name = entry.name;
    if (name.startsWith(".")) continue;
    const file = path.join(dir, name);
    if (entry.isDirectory()) {
      const skipped = ["node_modules", "dist", "build", "coverage", ".output"].includes(name);
      const fixtureDir = name.startsWith("__") && name.endsWith("_fixtures__");
      if (!skipped && !fixtureDir) walkInputs(file, out);
      continue;
    }
    if (/\.d\.[mc]?ts$/.test(name)) continue;
    const extension = path.extname(name).slice(1);
    if (["tsx", "jsx", "tsrx"].includes(extension)) {
      out.push(file);
    } else if (["ts", "js", "mts", "mjs"].includes(extension)) {
      const source = fs.readFileSync(file, "utf8");
      if (source.includes("use server") || source.includes("solid-js") || source.includes("lazy(")) {
        out.push(file);
      }
    }
  }
}
