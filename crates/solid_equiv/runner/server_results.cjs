"use strict";
// What a server function's call returns, on each side, under Solid 2.0.4's server-function
// runtime (`@solidjs/web/server-functions`): `solid/require-async-server-function`'s oracle.
//
// Input (stdin): a JSON array of `{ key, server, client, call, args, argsSource?, caller?,
// serverConfig?, clientConfig?, env? }` (`argsSource`: the source of the arguments' array, for
// values JSON cannot carry), `server` and `client` the module compiled by `transformDirectives` in
// each mode; `serverConfig`/`clientConfig` the source of an object handed to
// `configureServerFunctionsServer`/`configureServerFunctionsClient`. Each side is bundled for
// its platform (`node`, `browser` conditions) into its own module instance, under `env`
// (`production` by default, or `development`: the package condition and `NODE_ENV`). The
// client's `fetch` is the server's own HTTP handler (`handleServerFunctionRequest`), run in a
// request context, so a client call goes over the real wire format.
//
// Output (stdout): a JSON array of `{ key, reference, registry, client, serverCaller?,
// clientCaller? }`: `reference` the exported reference called in process on the server (in a
// request event), `registry` the registered function (`getServerFunction(id)`), `client` the
// client's reference; `caller` names another export run on both sides. Each result is
// `value:<json>` (a non-Promise returned synchronously; a bigint printed `<digits>n`), `promise:<json>` (a native Promise and
// what it resolves to), `rejected:<message>` or `throws:<message>` (thrown synchronously).

const { AsyncLocalStorage } = require("node:async_hooks");
const { requireFromCompiler, compilerDir } = require("./paths.cjs");

const esbuild = requireFromCompiler("esbuild");

// JSON, with a bigint written as `<digits>n` (JSON.stringify throws on one).
const print = (value) => JSON.stringify(value, (_, x) => (typeof x === "bigint" ? `${x}n` : x));

async function settle(call) {
  let result;
  try {
    result = call();
  } catch (error) {
    return "throws:" + (error && error.message);
  }
  if (!(result instanceof Promise)) return "value:" + print(result);
  try {
    return "promise:" + print(await result);
  } catch (error) {
    return "rejected:" + (error && error.message);
  }
}

async function bundle(code, conditions, extra, env = "production") {
  if (env === "development") conditions = [...conditions, "development"];
  const built = await esbuild.build({
    stdin: { contents: code + "\n" + extra, resolveDir: compilerDir, sourcefile: "probe.ts", loader: "ts" },
    bundle: true,
    write: false,
    format: "cjs",
    platform: "node",
    target: "es2022",
    logLevel: "silent",
    conditions,
    define: { "process.env.NODE_ENV": JSON.stringify(env) }
  });
  const module = { exports: {} };
  new Function("require", "module", "exports", built.outputFiles[0].text)(require, module, module.exports);
  return module.exports;
}

const event = (request) => ({ request, locals: {}, response: { headers: new Headers() } });

async function run(testCase) {
  const out = { key: testCase.key };
  try {
    const server = await bundle(
      testCase.server,
      ["node"],
      'export { getServerFunction as __registered, handleServerFunctionRequest as __handle, configureServerFunctionsServer as __configure } from "@solidjs/web/server-functions";',
      testCase.env
    );
    const client = await bundle(
      testCase.client,
      ["browser"],
      'export { configureServerFunctionsClient as __configure } from "@solidjs/web/server-functions";',
      testCase.env
    );
    const context = (globalThis[Symbol.for("solid.RequestContext")] ??= new AsyncLocalStorage());
    if (testCase.serverConfig) server.__configure(new Function(`return (${testCase.serverConfig});`)());
    client.__configure({
      fetch: (input, init) => {
        const request = new Request(new URL(String(input), "http://localhost"), init);
        request.headers.set("Sec-Fetch-Site", "same-origin");
        return context.run(event(request), () => server.__handle(request));
      },
      ...(testCase.clientConfig ? new Function(`return (${testCase.clientConfig});`)() : {})
    });
    const args = testCase.argsSource ? new Function(`return (${testCase.argsSource});`)() : testCase.args || [];
    const inRequest = (call) => context.run(event(new Request("http://localhost/")), () => settle(call));
    out.reference = await inRequest(() => server[testCase.call](...args));
    const id = /registerServerReference_1\("([^"]+)/.exec(testCase.server);
    out.registry = id ? await inRequest(() => server.__registered(id[1])(...args)) : "no registration";
    out.client = await settle(() => client[testCase.call](...args));
    if (testCase.caller) {
      out.serverCaller = await inRequest(() => server[testCase.caller](...args));
      out.clientCaller = await settle(() => client[testCase.caller](...args));
    }
  } catch (error) {
    out.error = String((error && error.stack) || error);
  }
  return out;
}

async function main() {
  let input = "";
  for await (const chunk of process.stdin) input += chunk;
  // A rejected client call the probe awaits is handled; the runtime's own bookkeeping
  // promises may still report one.
  process.on("unhandledRejection", () => {});
  const results = [];
  for (const testCase of JSON.parse(input)) results.push(await run(testCase));
  process.stdout.write(JSON.stringify(results));
}

main().catch((error) => {
  process.stderr.write(String((error && error.stack) || error));
  process.exit(1);
});
