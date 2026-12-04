// Deep nesting never aborts the process (#54): `transform` and `check` on Node's main thread
// answer, with output or a compile error, at 2k to 16k nesting levels. Before, `transform`
// overflowed the stack (a process abort) at about 4k nested elements (in the planner) or nested
// functions (in Oxc's parser). Each module runs in a child process: an overflow kills it with a
// signal, which no assertion in this process could observe.
//
// Three callers: Node's main thread (`transform`, `check`), a `worker_threads` Worker (its own
// stack, 4 MB by default) and the libuv thread pool (`transformAsync`).
//
// The native binding only: the WASI build's stack is the linker's (`solid_kernel::stack` does not
// grow it), and a wasm overflow is a trap, not a process abort.

const { spawnSync } = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");

const binding = path.resolve(__dirname, "../index.js");

// `[prefix, open, middle, close, suffix]`: `open` and `close` repeated per level.
const SHAPES = {
  functions: ["export function C() { return ", "function () { return ", "1", " }", " }"],
  iifes: ["export function C() { return ", "(() => ", "1", ")()", " }"],
  elements: ["export const x = ", "<div>", "a", "</div>", ";"],
  "jsx-in-expressions": ["export const x = <a>", "{<a>", "", "</a>}", "</a>;"],
  "show-callbacks": [
    'import { Show } from "solid-js"; export const x = ',
    "<Show when={a}>{() => ",
    "1",
    "}</Show>",
    ";"
  ],
  arrays: ["export const x = ", "[", "1", "]", ";"],
  "type-arguments": ["export type X = ", "A<", "B", ">", ";"]
};

const DEPTHS = [2000, 4000, 8000, 16000];

// Runs in the child, on the thread `THREAD` names: one line per call, `ok` or the error's first
// line.
const CHILD = `
const { Worker } = require("worker_threads");
const compiler = require(process.env.BINDING);
const source = require("fs").readFileSync(process.env.SOURCE, "utf8");
const answer = (call) => {
  try {
    call();
    return "ok";
  } catch (error) {
    return "error " + String(error && error.message).split("\\n")[0];
  }
};
const sync = () =>
  "transform " + answer(() => compiler.transform(source, { filename: "input.tsx" })) + "\\n" +
  "check " + answer(() => compiler.check(source, { filename: "input.tsx" })) + "\\n";
if (process.env.THREAD === "main") {
  process.stdout.write(sync());
} else if (process.env.THREAD === "worker") {
  const worker = new Worker(
    "const { parentPort, workerData } = require('worker_threads');" +
      "const NL = String.fromCharCode(10);" +
      "const compiler = require(workerData.binding);" +
      "const source = require('fs').readFileSync(workerData.source, 'utf8');" +
      "const answer = (call) => { try { call(); return 'ok'; } catch (error) { return 'error ' + String(error && error.message).split(NL)[0]; } };" +
      "parentPort.postMessage(" +
      "'transform ' + answer(() => compiler.transform(source, { filename: 'input.tsx' })) + NL +" +
      "'check ' + answer(() => compiler.check(source, { filename: 'input.tsx' })) + NL);",
    { eval: true, workerData: { binding: process.env.BINDING, source: process.env.SOURCE } }
  );
  worker.on("message", (message) => process.stdout.write(message));
  worker.on("error", (error) => process.stdout.write("worker error " + error.message + "\\n"));
} else {
  compiler.transformAsync(source, { filename: "input.tsx" }).then(
    () => process.stdout.write("transform ok\\ncheck ok\\n"),
    (error) => process.stdout.write("transform error " + String(error && error.message).split("\\n")[0] + "\\ncheck ok\\n")
  );
}
`;

// Node's main thread at every depth; a Worker and the thread pool at 4k and 16k levels.
const CALLERS = [
  ["main", DEPTHS],
  ["worker", [4000, 16000]],
  ["async", [4000, 16000]]
];

const describeNative = process.env.SOLID_COMPILER_TEST_WASI ? describe.skip : describe;

describeNative("deep nesting never aborts", () => {
  // The module goes through a file: a vitest worker's `spawnSync` with `input` can leave the
  // child waiting on its stdin.
  let directory;
  beforeAll(() => {
    directory = fs.mkdtempSync(path.join(os.tmpdir(), "solid-deep-nesting-"));
  });
  afterAll(() => {
    fs.rmSync(directory, { recursive: true, force: true });
  });

  for (const [name, [prefix, open, middle, close, suffix]] of Object.entries(SHAPES)) {
    for (const [thread, depths] of CALLERS) {
      for (const depth of depths) {
        test(`${name} at ${depth} levels, ${thread}`, () => {
          const source = prefix + open.repeat(depth) + middle + close.repeat(depth) + suffix;
          const file = path.join(directory, `${name}-${depth}-${thread}.tsx`);
          fs.writeFileSync(file, source);
          const child = spawnSync(process.execPath, ["-e", CHILD], {
            stdio: ["ignore", "pipe", "pipe"],
            env: { ...process.env, BINDING: binding, SOURCE: file, THREAD: thread },
            encoding: "utf8",
            maxBuffer: 1 << 26
          });
          expect(child.signal, child.stderr).toBe(null);
          expect(child.status, child.stderr).toBe(0);
          expect(child.stdout).toMatch(/^transform (ok|error .*)\ncheck (ok|error .*)\n$/);
        }, 120_000);
      }
    }
  }
});
