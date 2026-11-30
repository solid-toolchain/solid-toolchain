// Installs the packed tarballs (binaries.yml's `packages` artifact, or a local `npm pack`) into an
// empty project with npm, as README "Install from the Binaries artifacts" says, and type-checks a
// .tsrx file with the pinned tsrs: the diagnostic must come out at its .tsrx position. Proves the
// tarballs' layout end to end: the main package's exec entry (the sh script, or the native shim
// on Windows) finds the platform package's binary; no repository build is reachable from there.
//
//   node test/install.mjs <directory with the .tgz files> [platform]
//
// `platform` defaults to this machine's (darwin-arm64, linux-x64-gnu, linux-x64-musl,
// win32-x64-msvc, ...). Needs only Node and npm (no pnpm, no repository install): CI runs it in
// an Alpine container too.
import { execSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const packageDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const manifest = JSON.parse(readFileSync(path.join(packageDir, "package.json"), "utf8"));
const pins = ["tsrs", "solid-js", "@solidjs/web"].map(name => {
  const version = manifest.devDependencies[name].replace(/^[\^~]/, "");
  return `${name}@${version}`;
});

function hostPlatform() {
  const { platform, arch } = process;
  if (platform === "win32") return `win32-${arch}-msvc`;
  if (platform === "linux") {
    const glibc = process.report.getReport().header.glibcVersionRuntime;
    return `linux-${arch}-${glibc ? "gnu" : "musl"}`;
  }
  return `${platform}-${arch}`;
}

const dist = path.resolve(process.argv[2] ?? "dist");
const platform = process.argv[3] ?? hostPlatform();
const tarball = name => {
  const file = path.join(dist, `${name.replace(/^@/, "").replace("/", "-")}-${manifest.version}.tgz`);
  if (!readdirSync(dist).includes(path.basename(file))) throw new Error(`missing ${file}`);
  return file;
};
const main = tarball(manifest.name);
const platformTarball = tarball(`${manifest.name}-${platform}`);

const project = mkdtempSync(path.join(os.tmpdir(), "tsrx-mapper-install-"));
const run = command => execSync(command, { cwd: project, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
try {
  writeFileSync(path.join(project, "package.json"), JSON.stringify({ name: "install-test", private: true }));
  writeFileSync(
    path.join(project, "tsconfig.json"),
    JSON.stringify(
      {
        compilerOptions: {
          strict: true,
          noEmit: true,
          jsx: "preserve",
          jsxImportSource: "@solidjs/web",
          module: "esnext",
          moduleResolution: "bundler",
        },
        contentMappers: [{ package: manifest.name, extensions: [".tsrx"] }],
        include: ["src"],
      },
      null,
      2
    )
  );
  mkdirSync(path.join(project, "src"));
  writeFileSync(
    path.join(project, "src", "Rows.tsrx"),
    [
      "export function Rows(props: { rows: string[] }) @{",
      "  <ul>",
      "    @for (const row of props.rows) {",
      "      <li>{row.toFixed(1)}</li>",
      "    }",
      "  </ul>",
      "}",
      "",
    ].join("\n")
  );
  writeFileSync(
    path.join(project, "src", "main.ts"),
    'import { Rows } from "./Rows.tsrx";\nexport const app = Rows({ rows: [1] });\n'
  );
  const quote = file => `"${file}"`;
  console.log(`npm install ${pins.join(" ")} ${path.basename(main)} ${path.basename(platformTarball)}`);
  run(`npm install --no-audit --no-fund ${pins.join(" ")} ${quote(main)} ${quote(platformTarball)}`);
  let output;
  try {
    output = run("npx tsrs -p . --noEmit --runExternalCode --singleThreaded --pretty false");
  } catch (error) {
    output = `${error.stdout}${error.stderr}`;
  }
  output = output.replace(/\r\n/g, "\n").trimEnd();
  const expected = [
    "src/Rows.tsrx(4,16): error TS2551: Property 'toFixed' does not exist on type 'string'. Did you mean 'fixed'?",
    "src/main.ts(2,34): error TS2322: Type 'number' is not assignable to type 'string'.",
  ].join("\n");
  console.log(output);
  if (output !== expected) {
    console.log(`FAIL ${platform}: expected\n${expected}`);
    process.exit(1);
  }
  console.log(`pass ${platform}`);
} finally {
  rmSync(project, { recursive: true, force: true });
}
