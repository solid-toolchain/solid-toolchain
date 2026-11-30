"use strict";
// A worker for solid-diff's `Official` backend (src/official.rs): loads the napi binding of the
// `@solidjs/compiler` installed under argv[2] and answers one JSON request per stdin line,
// `{ fn, code, options }`, with five optional strings, each `<byte length>\n<bytes>` or `-1\n`.
// The binding's exports are called directly, as solid-diff calls this compiler's.

const path = require("path");
const readline = require("readline");

const root = path.resolve(process.argv[2]);
const binding = loadBinding();
// solid-diff runs with `/` as the working directory (relative filenames and roots resolve
// against it).
process.chdir("/");

function loadBinding() {
  const from = path.join(root, "node_modules", "@solidjs", "compiler");
  const tryRequire = name => {
    try {
      return require(require.resolve(name, { paths: [from, root] }));
    } catch {
      return null;
    }
  };
  const suffix = platformSuffix();
  const native = process.env.NAPI_RS_FORCE_WASI ? null : suffix && tryRequire(`@solidjs/compiler-${suffix}`);
  const binding = native || tryRequire("@solidjs/compiler-wasm32-wasi");
  if (!binding) throw new Error(`no @solidjs/compiler binding found under ${root}`);
  return binding;
}

function platformSuffix() {
  const { platform, arch } = process;
  if (platform === "darwin") return `darwin-${arch}`;
  if (platform === "win32" && arch === "x64") return "win32-x64-msvc";
  if (platform === "linux") {
    const musl = !process.report?.getReport?.().header?.glibcVersionRuntime;
    return `linux-${arch}-${musl ? "musl" : "gnu"}`;
  }
  return null;
}

function field(value) {
  if (value == null) return "-1\n";
  const text = String(value);
  return `${Buffer.byteLength(text)}\n${text}`;
}

function answer(request) {
  let result;
  try {
    result = binding[request.fn](request.code, request.options);
  } catch (error) {
    return field(error && error.message != null ? error.message : String(error)) + "-1\n".repeat(4);
  }
  if (request.fn === "transformDirectives") {
    const functions = (result.functions || [])
      .map(f => `${f.id}\t${f.name}\t${(f.exports || []).join(",")}`)
      .join("\n");
    return "-1\n" + field(result.code) + field(result.map) + field(result.valid ? "true" : "false") + field(functions);
  }
  return "-1\n" + field(result.code) + field(result.map) + field(result.css) + field(result.cssHash);
}

const lines = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
lines.on("line", line => {
  if (!line) return;
  process.stdout.write(answer(JSON.parse(line)));
});
