// The compiler's diagnostics reach Vite (fork addition): a compile error is raised through the
// plugin context at the compiler's position, keeping its code and fix suggestions; warnings
// are Vite warnings.
import compiler from '@yumemi-thomas/solid-toolchain-compiler';
import { describe, expect, it } from 'vitest';
import { nativeTransform } from './compile-diagnostics.js';

const SOURCE = 'const v = <C ref={a?.[k]} />;';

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
    const error: any = await nativeTransform(ctx, compile, SOURCE, SOURCE).catch((e) => e);
    expect(raised).toHaveLength(1);
    expect(raised[0].position).toBe(SOURCE.indexOf('a?.[k]'));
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
    const result = await nativeTransform(ctx, Promise.resolve({ code: '', diagnostics }), 'ab', 'ab');
    expect(result.code).toBe('');
    expect(warned).toEqual([{ warning: { message: 'careful', code: 'solid/example' }, position: 2 }]);
  });
});
