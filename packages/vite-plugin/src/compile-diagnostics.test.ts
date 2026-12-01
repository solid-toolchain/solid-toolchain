// The compiler's diagnostics reach Vite (fork addition): a compile error is raised through the
// plugin context at the compiler's position, keeping its code and fix suggestions; warnings
// are Vite warnings.
import compiler from '@yumemi-thomas/solid-toolchain-compiler';
import { describe, expect, it } from 'vitest';
import { nativeTransform, ReportedDiagnostics } from './compile-diagnostics.js';

const SOURCE = 'const v = <C ref={a?.[k]} />;';
const WARNING = {
  code: 'solid/example',
  severity: 'warning',
  message: 'careful',
  start: 2,
  end: 3,
  line: 1,
  column: 2,
  suggestions: [],
};

function context() {
  const raised: { error: any; position?: number }[] = [];
  const warned: { warning: any; position?: number }[] = [];
  return {
    raised,
    warned,
    ctx: {
      error(error: any, position?: number): never {
        raised.push({ error, position });
        throw error;
      },
      warn(warning: any, position?: number) {
        warned.push({ warning, position });
      },
    } as any,
  };
}

describe('nativeTransform', () => {
  it('raises a compile error at its position, with its suggestions', async () => {
    const { ctx, raised } = context();
    const compile = compiler.transformAsync(SOURCE, { filename: 'input.tsx' });
    const error: any = await nativeTransform(ctx, compile, SOURCE, SOURCE, {
      id: '/src/input.tsx',
    }).catch((e) => e);
    expect(raised).toHaveLength(1);
    expect(error.loc).toEqual({
      file: '/src/input.tsx',
      line: 1,
      column: SOURCE.indexOf('a?.[k]'),
    });
    expect(error.frame).toContain('> 1 | const v');
    expect(error.message).toMatch(
      /\(solid\/ref-optional-target\)\n {2}Fix: Assign through a callback ref$/,
    );
    expect(error.code).toBe('solid/ref-optional-target');
    expect(error.diagnostics[0].suggestions[0].message).toBe('Assign through a callback ref');
  });

  it('leaves the position out when the compiler read rewritten code', async () => {
    const { ctx, raised } = context();
    const rewritten = `/* rewritten */ ${SOURCE}`;
    const compile = compiler.transformAsync(rewritten, { filename: 'input.tsx' });
    const error: any = await nativeTransform(ctx, compile, rewritten, SOURCE).catch((e) => e);
    expect(raised).toHaveLength(0);
    expect(error.diagnostics).toHaveLength(1);
  });

  it('reports warnings through the context', async () => {
    const { ctx, warned } = context();
    const diagnostics = [
      {
        code: 'solid/example',
        severity: 'warning',
        message: 'careful',
        start: 2,
        end: 3,
        line: 1,
        column: 2,
        suggestions: [],
      },
    ];
    const result = await nativeTransform(
      ctx,
      Promise.resolve({ code: '', diagnostics }),
      'ab',
      'ab',
    );
    expect(result.code).toBe('');
    expect(warned).toHaveLength(1);
    expect(warned[0].warning).toMatchObject({
      message: 'careful (solid/example)',
      code: 'solid/example',
    });
  });

  it('reports a warning at its line and column, with a frame and the fix', async () => {
    const { ctx, warned } = context();
    const source = 'a\nb\nc\nd\ne\n';
    const diagnostics = [
      {
        ...WARNING,
        start: 6,
        end: 7,
        line: 4,
        column: 0,
        suggestions: [{ message: 'do', edits: [] }],
      },
    ];
    await nativeTransform(ctx, Promise.resolve({ diagnostics }), source, source, { id: '/x.tsx' });
    expect(warned).toEqual([
      {
        warning: {
          message: 'careful (solid/example)\n  Fix: do',
          code: 'solid/example',
          id: '/x.tsx',
          loc: { file: '/x.tsx', line: 4, column: 0 },
          frame: '  2 | b\n  3 | c\n> 4 | d\n    | ^\n  5 | e\n  6 | ',
        },
      },
    ]);
  });

  it('puts the location and frame in the message for vite build', async () => {
    const { ctx, warned } = context();
    await nativeTransform(ctx, Promise.resolve({ diagnostics: [WARNING] }), 'ab', 'ab', {
      id: '/x.tsx',
      inlineLocation: true,
    });
    expect(warned[0].warning).toEqual({
      message: 'careful (solid/example)\n  at /x.tsx:1:3\n> 1 | ab\n    |   ^',
      code: 'solid/example',
    });
  });

  it('maps positions back through the rewrites before the compile', async () => {
    const { ctx, warned } = context();
    const source = 'x\nconst v = 1;\n';
    const compiled = '// one\n// two\nx\nconst v = 1;\n';
    // `compiled` line n+2 is `source` line n.
    const map = { version: 3, sources: ['s'], names: [], mappings: ';;AAAA;AACA,MAAM' };
    const diagnostics = [{ ...WARNING, line: 4, column: 6 }];
    await nativeTransform(ctx, Promise.resolve({ diagnostics }), compiled, source, {
      id: '/x.tsx',
      map: () => map,
    });
    expect(warned[0].warning.loc).toEqual({ file: '/x.tsx', line: 2, column: 6 });
  });

  it('reports a problem once per file version', async () => {
    const { ctx, warned } = context();
    const reported = new ReportedDiagnostics();
    const report = { id: '/x.tsx', reported };
    const once = () => Promise.resolve({ diagnostics: [WARNING] });
    await nativeTransform(ctx, once(), 'ab', 'ab', report);
    await nativeTransform(ctx, once(), 'ab', 'ab', report);
    expect(warned).toHaveLength(1);
    await nativeTransform(ctx, once(), 'ab ', 'ab ', report);
    expect(warned).toHaveLength(2);
    await nativeTransform(ctx, once(), 'ab', 'ab', { id: '/y.tsx', reported });
    expect(warned).toHaveLength(3);
  });
});
