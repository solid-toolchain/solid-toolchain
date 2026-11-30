// Re-vendors upstream Solid's compile inputs into conformance/solid/, from a Solid checkout or
// from GitHub:
//
//   node scripts/sync-conformance.mjs <path-to-solid-checkout> [<git-ref>]   # default HEAD
//   node scripts/sync-conformance.mjs --github [<git-ref>] [--repo <owner/name>]
//
// With --github the tree is downloaded from GitHub (default repository solidjs/solid; set
// GITHUB_TOKEN to raise the API rate limit). The default ref is the latest GitHub release of
// `@solidjs/compiler` (the changesets tag `@solidjs/compiler@<version>`), so the inputs come from
// the release whose compiler `solid-diff --official` compares against.
//
// Copies, at that ref:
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

const args = process.argv.slice(2);
const option = name => {
  const i = args.indexOf(name);
  if (i < 0) return undefined;
  const [, value] = args.splice(i, 2);
  return value;
};
const github = args.includes("--github");
if (github) args.splice(args.indexOf("--github"), 1);
const repoName = option("--repo") ?? "solidjs/solid";
const usage =
  "usage: node scripts/sync-conformance.mjs <path-to-solid-checkout> [<git-ref>]\n" +
  "       node scripts/sync-conformance.mjs --github [<git-ref>] [--repo <owner/name>]";
if (!github && !args[0]) {
  console.error(usage);
  process.exit(2);
}

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const target = path.join(repo, "conformance/solid");
const roots = ["LICENSE", "packages/babel-plugin/test", "packages/web/test", "examples"];

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "solid-conformance-"));
try {
  const tree = path.join(scratch, "tree");
  fs.mkdirSync(tree);
  const { commit, ref } = github
    ? await fromGitHub(args[0], tree)
    : fromCheckout(args[0], args[1] ?? "HEAD", tree);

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
  const source = github ? ` (github.com/${repoName})` : "";
  fs.writeFileSync(path.join(target, "UPSTREAM"), `${commit} ${ref}${source}\n`);
  console.log(`conformance/solid: ${picked.length} files from ${commit} (${ref})`);
} finally {
  fs.rmSync(scratch, { recursive: true, force: true });
}

function fromCheckout(checkout, ref, tree) {
  const git = (...rest) => execFileSync("git", ["-C", checkout, ...rest], { encoding: "utf8" });
  const commit = git("rev-parse", `${ref}^{commit}`).trim();
  const archive = path.join(scratch, "tree.tar");
  execFileSync("git", ["-C", checkout, "archive", "-o", archive, commit, ...roots]);
  execFileSync("tar", ["-xf", archive, "-C", tree]);
  return { commit, ref };
}

async function fromGitHub(requested, tree) {
  const api = async (url, accept = "application/vnd.github+json") => {
    const headers = { accept, "user-agent": "solid-toolchain-sync-conformance" };
    if (process.env.GITHUB_TOKEN) headers.authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
    const response = await fetch(url.startsWith("https:") ? url : `https://api.github.com/${url}`, {
      headers
    });
    if (!response.ok) throw new Error(`GitHub ${url}: ${response.status} ${response.statusText}`);
    return response;
  };
  const ref = requested ?? (await latestCompilerRelease(api));
  const commit = (
    await (await api(`repos/${repoName}/commits/${encodeURIComponent(ref)}`, "application/vnd.github.sha")).text()
  ).trim();
  const archive = path.join(scratch, "tree.tar.gz");
  const tarball = await api(`repos/${repoName}/tarball/${commit}`);
  fs.writeFileSync(archive, Buffer.from(await tarball.arrayBuffer()));
  // The tarball's single top directory is `<owner>-<repo>-<sha>/`.
  const full = path.join(scratch, "full");
  fs.mkdirSync(full);
  execFileSync("tar", ["-xzf", archive, "-C", full, "--strip-components=1"]);
  for (const root of roots) {
    const from = path.join(full, root);
    if (fs.existsSync(from)) fs.cpSync(from, path.join(tree, root), { recursive: true });
  }
  return { commit, ref };
}

// The newest release tagged `@solidjs/compiler@<version>`.
async function latestCompilerRelease(api) {
  for (let page = 1; page <= 10; page++) {
    const releases = await (await api(`repos/${repoName}/releases?per_page=100&page=${page}`)).json();
    const release = releases.find(
      release => !release.draft && !release.prerelease && release.tag_name.startsWith("@solidjs/compiler@")
    );
    if (release) return release.tag_name;
    if (releases.length < 100) break;
  }
  throw new Error(`no @solidjs/compiler release found in ${repoName}`);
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
