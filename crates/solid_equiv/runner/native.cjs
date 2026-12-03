"use strict";
// The engine's own oracle for the mode facts, with no compiler and no bundler in between: for
// the shapes a bundler rewrites (esbuild turns a function declared in a `switch` case into a
// `let` of that case, which a call from another case then finds uninitialized).
//
// Input (stdin): a JSON array of `{ key, source }`, each source strict JavaScript with no
// import or export, calling `m(name)`. Output (stdout): a JSON array of `{ key, marks, errors }`.

async function main() {
  let input = "";
  for await (const chunk of process.stdin) input += chunk;
  const results = [];
  for (const { key, source } of JSON.parse(input)) {
    const marks = [];
    const errors = [];
    try {
      new Function("m", '"use strict";\n' + source)((name) => marks.push(name));
    } catch (error) {
      errors.push("eval: " + (error && error.message || String(error)));
    }
    results.push({ key, marks, errors });
  }
  process.stdout.write(JSON.stringify(results));
}

main().catch((error) => {
  process.stderr.write(String(error && error.stack || error));
  process.exit(1);
});
