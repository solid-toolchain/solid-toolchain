// Compile errors as data (ARCHITECTURE.md D5): `transform` and `transformAsync` throw the
// compiler's message as before, with the error's stable `code` and its `diagnostics` (the
// error first): a UTF-16 range, a line and column, and fix suggestions whose edits, applied to
// the source, compile.

const compiler = require("../index.js");

/** `source` with a suggestion's edits (UTF-16 offsets, in source order) applied. */
function apply(source, suggestion) {
  let out = "";
  let at = 0;
  for (const edit of suggestion.edits) {
    out += source.slice(at, edit.start) + edit.replacement;
    at = edit.end;
  }
  return out + source.slice(at);
}

function thrown(run) {
  try {
    run();
  } catch (error) {
    return error;
  }
  throw new Error("expected a compile error");
}

describe("compile errors carry their diagnostics", () => {
  // Non-ASCII before the error: offsets are UTF-16, as JavaScript strings index.
  const source = "// é🚀\nconst v = <C ref={a?.[k]} />;";
  const options = { filename: "input.tsx" };

  it("throws the message with the code, range and fix", () => {
    const error = thrown(() => compiler.transform(source, options));
    expect(error.message).toMatch(/A component ref cannot be an optional chain/);
    expect(error.code).toBe("solid/ref-optional-target");
    expect(error.diagnostics).toHaveLength(1);
    const [diagnostic] = error.diagnostics;
    expect(diagnostic).toMatchObject({
      code: "solid/ref-optional-target",
      severity: "error",
      line: 2,
      column: 18
    });
    expect(source.slice(diagnostic.start, diagnostic.end)).toBe("a?.[k]");
    expect(diagnostic.suggestions).toHaveLength(1);
    const fixed = apply(source, diagnostic.suggestions[0]);
    expect(fixed).toBe(
      "// é🚀\nconst v = <C ref={(el) => { const target = a; if (target != null) target[k] = el; }} />;"
    );
    expect(() => compiler.transform(fixed, options)).not.toThrow();
  });

  it("rejects transformAsync with the same error", async () => {
    const error = await compiler.transformAsync(source, options).then(
      () => {
        throw new Error("expected a compile error");
      },
      (error) => error
    );
    expect(error.code).toBe("solid/ref-optional-target");
    expect(error.diagnostics[0].suggestions).toHaveLength(1);
  });

  it("moves a misplaced import to the module top", () => {
    const misplaced = 'const v = <div />;\nfunction f() {\n  import y from "y";\n  return y;\n}';
    const error = thrown(() => compiler.transform(misplaced, options));
    expect(error.code).toBe("solid/module-declaration-position");
    const fixed = apply(misplaced, error.diagnostics[0].suggestions[0]);
    expect(fixed.startsWith('import y from "y";\n')).toBe(true);
    expect(() => compiler.transform(fixed, options)).not.toThrow();
  });

  it("gives a parse error a code and no fix", () => {
    const error = thrown(() => compiler.transform("const v = <div>;", options));
    expect(error.code).toBe("solid/parse");
    expect(error.diagnostics[0].suggestions).toEqual([]);
  });

  it("keeps a successful result's shape", () => {
    const result = compiler.transform("const v = <div />;", options);
    expect(Object.keys(result).sort()).toEqual(["code", "map"]);
  });
});
