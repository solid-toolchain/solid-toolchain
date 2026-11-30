// Type-check a generated project of N `.tsrx` components (each with props, `@for`, `@if`, a
// local signal-free computation, and a child imported from the previous file), best of R runs:
//   - tsrs + mapper, single-threaded and default threads: the package as installed
//     (bin/solid-tsrx-mapper execs the platform package's binary);
//   - the same "via node": through `node launcher.mjs`, the fallback (the only path before the
//     sh/native entry);
//   - tsrs on the pre-projected `.tsx` mirror (no mapper: the mapper's overhead);
//   - TypeScript 7.1 (tsgo, the Go original) + mapper, and on the mirror;
//   - tsc (TypeScript 6, this package's devDependency) on the mirror.
// The mirror is the mapper's own output written to `<name>.tsrx.tsx`, so `./C1.tsrx` imports
// resolve unchanged; the tsc arm therefore excludes the projection cost a Volar-style host also
// pays (the mapper's --stats projection time bounds it).
//
//   node test/bench.mjs [N=1000] [R=5]      (SOLID_TSRX_MAPPER_BINARY or a release build)
// BENCH_ERROR=1 plants one type error in C0 (every arm must report it); BENCH_DIR sets the
// scratch directory.
import { spawn, spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { packageDir, runTsrs, stage, tsgoVersion, tsrsVersion } from "./tsrs.mjs";

const count = Number(process.argv[2] ?? 1000);
const runs = Number(process.argv[3] ?? 5);
const require = createRequire(path.join(packageDir, "package.json"));
const scratch = process.env.BENCH_DIR ?? os.tmpdir();

function component(index) {
  const child = index > 0 ? `C${index - 1}` : null;
  return `${child ? `import { ${child} } from "./${child}.tsrx";\n` : ""}
export type Item${index} = { id: number; label: string; tags: string[] };

export function C${index}(props: { items: Item${index}[]; title: string; open?: boolean }) @{
  const total = props.items.reduce((sum, item) => sum + item.tags.length, 0);
  <section class="c${index}">
    <h2>{props.title} ({total})</h2>
    @if (props.open) {
      <ul>
        @for (const item of props.items) {
          <li data-id={item.id}>{item.label.toUpperCase()} {item.tags.join(", ")}${
            process.env.BENCH_ERROR && index === 0 ? "{item.id.toUpperCase()}" : ""
          }</li>
        }
      </ul>
    } @else {
      <p>closed</p>
    }
    ${child ? `<${child} items={props.items} title={props.title.trim()} open={!props.open} />` : ""}
  </section>
}
`;
}

function writeProject(dir) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(path.join(dir, "src"), { recursive: true });
  const tsconfig = JSON.parse(
    readFileSync(path.join(packageDir, "test", "fixtures", "app", "tsconfig.json"), "utf8")
  );
  writeFileSync(path.join(dir, "tsconfig.json"), JSON.stringify(tsconfig, null, 2));
  for (let index = 0; index < count; index++) {
    writeFileSync(path.join(dir, "src", `C${index}.tsrx`), component(index));
  }
}

/** Projects every file through the mapper binary (the same protocol tsrs speaks). */
async function project(files) {
  const launcher = path.join(packageDir, "launcher.mjs");
  // The mapper's own summary (summed projection time across workers) goes to stderr at exit.
  const child = spawn(process.execPath, [launcher], {
    stdio: ["pipe", "pipe", "inherit"],
    env: { ...process.env, SOLID_TSRX_MAPPER_STATS: "1" }
  });
  const pending = new Map();
  let buffer = Buffer.alloc(0);
  child.stdout.on("data", chunk => {
    buffer = Buffer.concat([buffer, chunk]);
    for (;;) {
      const end = buffer.indexOf("\r\n\r\n");
      if (end < 0) return;
      const length = Number(/Content-Length:\s*(\d+)/i.exec(buffer.subarray(0, end).toString())[1]);
      if (buffer.length < end + 4 + length) return;
      const message = JSON.parse(buffer.subarray(end + 4, end + 4 + length).toString());
      buffer = buffer.subarray(end + 4 + length);
      pending.get(message.id)?.(message);
    }
  });
  let id = 0;
  const call = (method, params) =>
    new Promise(resolve => {
      pending.set(++id, resolve);
      const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
      child.stdin.write(`Content-Length: ${body.length}\r\n\r\n`);
      child.stdin.write(body);
    });
  await call("initialize", { positionEncodings: ["utf-8"] });
  await call("openProject", { configFileName: "", projectHandle: "bench", compilerOptions: {} });
  const results = await Promise.all(
    files.map(file =>
      call("transform", { fileName: file, content: readFileSync(file, "utf8"), projectHandle: "bench" })
    )
  );
  child.stdin.end();
  await new Promise(resolve => child.on("exit", resolve));
  return results.map(message => message.result.text);
}

function best(label, fn) {
  const times = [];
  let last;
  for (let run = 0; run < runs; run++) {
    const started = process.hrtime.bigint();
    last = fn();
    times.push(Number(process.hrtime.bigint() - started) / 1e6);
  }
  const errors = last.output ? last.output.split("\n").filter(line => /error /.test(line)).length : 0;
  console.log(
    `${label.padEnd(34)} best ${Math.min(...times).toFixed(0).padStart(6)} ms   median ${times
      .sort((a, b) => a - b)
      [Math.floor(times.length / 2)].toFixed(0)
      .padStart(6)} ms   errors ${errors}`
  );
  if (errors) console.log(last.output.split("\n").slice(0, 5).join("\n"));
}

const source = path.join(scratch, `tsrx-bench-src-${count}`);
writeProject(source);
const [dir, cleanup] = stage(source, scratch, "installed");
const [launched, cleanupLaunched] = stage(source, scratch, "repository");
const [mirror, cleanupMirror] = stage(source, scratch);
try {
  const files = Array.from({ length: count }, (_, index) => path.join(mirror, "src", `C${index}.tsrx`));
  const started = process.hrtime.bigint();
  const texts = await project(files);
  const projectMs = Number(process.hrtime.bigint() - started) / 1e6;
  for (const [index, file] of files.entries()) {
    rmSync(file);
    writeFileSync(`${file}.tsx`, texts[index]);
  }
  const mirrorConfig = path.join(mirror, "tsconfig.json");
  const config = JSON.parse(readFileSync(mirrorConfig, "utf8"));
  delete config.contentMappers;
  writeFileSync(mirrorConfig, JSON.stringify(config, null, 2));

  console.log(
    `${count} .tsrx components, best of ${runs}; ${tsrsVersion()}; tsgo ${tsgoVersion()}; ${os.cpus().length} CPUs`
  );
  console.log(`mapper alone (launcher + ${count} transforms over the protocol): ${projectMs.toFixed(0)} ms`);
  best("tsrs + mapper (--singleThreaded)", () => runTsrs(dir, ["--singleThreaded"]));
  best("tsrs + mapper (default threads)", () => runTsrs(dir));
  best("tsrs + mapper via node (single)", () => runTsrs(launched, ["--singleThreaded"]));
  best("tsrs + mapper via node (threads)", () => runTsrs(launched));
  best("tsrs, mirror (--singleThreaded)", () => runTsrs(mirror, ["--singleThreaded"]));
  best("tsrs, mirror (default threads)", () => runTsrs(mirror));
  best("tsgo + mapper (--singleThreaded)", () => runTsrs(dir, ["--singleThreaded"], process.env, "tsgo"));
  best("tsgo + mapper (default threads)", () => runTsrs(dir, [], process.env, "tsgo"));
  best("tsgo, mirror (--singleThreaded)", () => runTsrs(mirror, ["--singleThreaded"], process.env, "tsgo"));
  best("tsgo, mirror (default threads)", () => runTsrs(mirror, [], process.env, "tsgo"));
  const tsc = path.join(path.dirname(require.resolve("typescript/package.json")), "bin", "tsc");
  const tscVersion = spawnSync(process.execPath, [tsc, "--version"], { encoding: "utf8" }).stdout.trim();
  best(`tsc ${tscVersion.replace("Version ", "")}, projected mirror`, () => {
    const result = spawnSync(process.execPath, [tsc, "-p", ".", "--noEmit", "--pretty", "false"], {
      cwd: mirror,
      encoding: "utf8"
    });
    return { output: (result.stdout + result.stderr).trimEnd() };
  });
} finally {
  cleanup();
  cleanupLaunched();
  cleanupMirror();
  rmSync(source, { recursive: true, force: true });
}
