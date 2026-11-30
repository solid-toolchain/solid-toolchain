// The package version is part of tsrs's (and tsgo's) cache key for mapper output (`name@version`,
// design §1.1), so the projection must not change under the same version. This checks:
//
// 1. lockstep: every platform package (npm/<platform>) has the main package's version, and the
//    main package lists exactly those packages as optionalDependencies at that version;
// 2. projection: the SHA-256 of `solid-tsrx-mapper --transform` over every test/fixtures .tsrx
//    (virtual text, span map, diagnostics) equals test/projection.json's, recorded for the
//    current version.
//
// When the projection changes, bump `version` in package.json (npm/*/package.json and
// optionalDependencies follow: `UPDATE=1` rewrites them), then `UPDATE=1 node test/version.mjs`
// re-records the hash; it refuses while the version still equals the recorded one.
//
//   node test/version.mjs   (the newer of target/{release,debug}, or SOLID_TSRX_MAPPER_BINARY)
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { built, packageDir } from "./tsrs.mjs";

const update = Boolean(process.env.UPDATE);
const read = file => JSON.parse(readFileSync(file, "utf8"));
const write = (file, value) => writeFileSync(file, `${JSON.stringify(value, null, 2)}\n`);
const errors = [];

// 1. Lockstep.
const manifestPath = path.join(packageDir, "package.json");
const manifest = read(manifestPath);
const { version } = manifest;
const npmDir = path.join(packageDir, "npm");
const platforms = readdirSync(npmDir).sort();
const expectedOptional = {};
for (const platform of platforms) {
  const file = path.join(npmDir, platform, "package.json");
  const platformManifest = read(file);
  const name = `${manifest.name}-${platform}`;
  if (platformManifest.name !== name) errors.push(`${file}: name is not ${name}`);
  if (platformManifest.version !== version) {
    if (update) write(file, { ...platformManifest, version });
    else errors.push(`${file}: version ${platformManifest.version}, not ${version}`);
  }
  expectedOptional[name] = version;
}
const sorted = deps => JSON.stringify(Object.entries(deps ?? {}).sort());
if (sorted(manifest.optionalDependencies) !== sorted(expectedOptional)) {
  if (update) write(manifestPath, { ...manifest, optionalDependencies: expectedOptional });
  else errors.push(`package.json: optionalDependencies must be ${JSON.stringify(expectedOptional)}`);
}

// 2. Projection hash.
const fixtures = path.join(packageDir, "test", "fixtures");
const files = readdirSync(fixtures, { recursive: true })
  .map(file => file.split(path.sep).join("/"))
  .filter(file => file.endsWith(".tsrx"))
  .sort();
const exe = process.platform === "win32" ? "solid-tsrx-mapper.exe" : "solid-tsrx-mapper";
const binary = process.env.SOLID_TSRX_MAPPER_BINARY || built(exe);
if (!binary) throw new Error("no build of solid-tsrx-mapper: run `pnpm run build`");
const output = execFileSync(binary, ["--transform", ...files], { cwd: fixtures, encoding: "utf8" });
const sha256 = createHash("sha256").update(output).digest("hex");
const lockPath = path.join(packageDir, "test", "projection.json");
const lock = read(lockPath);
const current = { version, files: files.length, sha256 };
if (lock.sha256 !== sha256 || lock.files !== files.length) {
  if (lock.version === version) {
    errors.push(
      `the projection of test/fixtures changed (sha256 ${sha256}, recorded ${lock.sha256}) under ` +
        `version ${version}: bump package.json's version (tsrs caches mapper output by ` +
        `name@version), then run UPDATE=1 node test/version.mjs`
    );
  } else if (update) {
    write(lockPath, current);
    console.log(`recorded the projection hash for ${version}`);
  } else {
    errors.push(`the projection changed and the version is bumped: run UPDATE=1 node test/version.mjs`);
  }
} else if (lock.version !== version) {
  if (update) write(lockPath, current);
  else errors.push(`test/projection.json records version ${lock.version}, not ${version}: run UPDATE=1 node test/version.mjs`);
}

if (errors.length) {
  for (const error of errors) console.log(`FAIL ${error}`);
  process.exit(1);
}
console.log(`pass: ${platforms.length} platform packages at ${version}; projection of ${files.length} files ${sha256}`);
