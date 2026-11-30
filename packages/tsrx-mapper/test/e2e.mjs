// End to end with the real tsrs (the pinned devDependency): each test/fixtures/<case> is a
// project whose tsconfig declares this package as the `.tsrx` content mapper. tsrs runs
// single-threaded (deterministic order, tsrs#725) and its output must equal the case's
// expected.txt: diagnostics at their `.tsrx` file(line,col). `UPDATE=1` rewrites the goldens.
//
//   pnpm run build && pnpm test        (or SOLID_TSRX_MAPPER_BINARY=/path/to/solid-tsrx-mapper)
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { packageDir, runTsrs, stage, tsrsVersion } from "./tsrs.mjs";

const fixtures = path.join(packageDir, "test", "fixtures");
console.log(tsrsVersion());
let failed = 0;
for (const name of readdirSync(fixtures).sort()) {
  const expectedPath = path.join(fixtures, name, "expected.txt");
  const [dir, cleanup] = stage(path.join(fixtures, name));
  try {
    const { output } = runTsrs(dir, ["--singleThreaded"]);
    if (process.env.UPDATE) {
      writeFileSync(expectedPath, `${output}\n`);
      console.log(`updated ${name}`);
      continue;
    }
    const expected = existsSync(expectedPath) ? readFileSync(expectedPath, "utf8").trimEnd() : "";
    if (output === expected) {
      console.log(`pass ${name}`);
    } else {
      failed++;
      console.log(`FAIL ${name}\n--- expected\n${expected}\n--- actual\n${output}`);
    }
  } finally {
    cleanup();
  }
}
process.exit(failed ? 1 : 0);
