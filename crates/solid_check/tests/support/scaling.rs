//! The scaling kit (FACTS2 Z): [`assert_linear`] times a fact or a rule at n, 2n and 4n and fails
//! on super-linear growth, tolerant to noise; [`shapes`] is the catalog of inputs the reviews
//! found super-linear costs with (one shape per way a module grows).
//!
//! Standard library only, so a crate whose tests cannot depend on `solid_check` includes it by
//! path (`#[path = "../../solid_check/tests/support/scaling.rs"] mod scaling;`).

#![allow(dead_code)]

use std::time::{Duration, Instant};

/// How much slower 4n may be than n: linear is 4 (n log n about 4.5 at these sizes), quadratic
/// 16. The midpoint, so a quadratic fails and a linear cost twice as noisy as expected passes.
pub const MAX_RATIO: u32 = 8;

/// Below this at 4n, a measure is noise (a scheduler slice, an allocator's page): it passes.
pub const NOISE: Duration = Duration::from_millis(5);

/// Each size is timed this many times; the fastest run counts (noise only ever adds time).
const RUNS: usize = 3;

/// A failed comparison is measured again this many times before it fails: a quadratic fails
/// every attempt, a noisy linear cost seldom twice.
const ATTEMPTS: usize = 3;

/// The times at n, 2n and 4n ([`assert_linear`]), for a cost table.
#[derive(Clone, Copy, Debug)]
pub struct Scaling {
    pub n: usize,
    pub times: [Duration; 3],
}

impl Scaling {
    /// How much slower 4n was than n.
    pub fn ratio(&self) -> f64 {
        self.times[2].as_secs_f64() / self.times[0].as_secs_f64().max(1e-9)
    }

    fn linear(&self) -> bool {
        self.times[2] <= self.times[0] * MAX_RATIO + NOISE
    }
}

impl std::fmt::Display for Scaling {
    /// One row of a cost table: `n | t(n) | t(2n) | t(4n) | t(4n)/t(n)`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ms = |time: Duration| time.as_secs_f64() * 1000.0;
        write!(
            f,
            "{} | {:.2} ms | {:.2} ms | {:.2} ms | {:.2}×",
            self.n,
            ms(self.times[0]),
            ms(self.times[1]),
            ms(self.times[2]),
            self.ratio()
        )
    }
}

/// Asserts that `measure` grows linearly on `prepare`'s inputs of size `n`, `2n` and `4n`: each
/// input is built once (not timed), measured [`RUNS`] times (the fastest counts), after one
/// warm-up at `n`; 4n may cost at most [`MAX_RATIO`] times n, plus [`NOISE`]. A failing
/// comparison is measured again, up to [`ATTEMPTS`] times. Prints the row (`name | n | …`, see
/// [`Scaling`]'s `Display`) on stderr and returns it.
pub fn assert_linear<I, T>(
    name: &str,
    n: usize,
    prepare: impl Fn(usize) -> I,
    mut measure: impl FnMut(&I) -> T,
) -> Scaling {
    let inputs = [prepare(n), prepare(2 * n), prepare(4 * n)];
    std::hint::black_box(measure(&inputs[0]));
    let mut last = None;
    for _ in 0..ATTEMPTS {
        let mut times = [Duration::MAX; 3];
        for (time, input) in times.iter_mut().zip(&inputs) {
            for _ in 0..RUNS {
                let start = Instant::now();
                std::hint::black_box(measure(input));
                *time = (*time).min(start.elapsed());
            }
        }
        let scaling = Scaling { n, times };
        if scaling.linear() {
            eprintln!("scaling: {name} | {scaling}");
            return scaling;
        }
        last = Some(scaling);
    }
    let scaling = last.expect("measured");
    panic!(
        "{name} is super-linear: n | t(n) | t(2n) | t(4n) | ratio = {scaling} (at most {MAX_RATIO}× + {NOISE:?})"
    );
}

/// The shape catalog: each builds an ES module (TSX) of size `n` growing one way, the ways the
/// reviews found a fact or a rule super-linear (FACTS2 §1.3, §5). A shape that nests (`+` to the
/// right, callbacks) goes past the depth gate within its first sizes; it stays in the catalog so
/// the gate itself is timed.
pub mod shapes {
    use std::fmt::Write as _;

    /// A shape: its name and its builder.
    pub type Shape = (&'static str, fn(usize) -> String);

    /// Every shape.
    pub const ALL: [Shape; 10] = [
        ("sibling candidates", sibling_candidates),
        ("repeated attributes", repeated_attributes),
        ("one-element components", one_element_components),
        ("imports sharing a long specifier", imports_long_specifier),
        ("left + chain", left_plus_chain),
        ("right + chain", right_plus_chain),
        ("nested callbacks", nested_callbacks),
        ("top-level exports", top_level_exports),
        ("one long comment with many triggers", long_comment),
        ("keys of one object", object_keys),
    ];

    /// `n` sibling elements, each a candidate of the class rules (a dynamic string `class`).
    pub fn sibling_candidates(n: usize) -> String {
        let mut source = String::from("export const C = () => (\n  <section>\n");
        for index in 0..n {
            writeln!(
                source,
                "    <p class={{\"a \" + (x() ? \"b\" : \"\")}} title=\"t{index}\">{index}</p>"
            )
            .unwrap();
        }
        source.push_str("  </section>\n);\n");
        source
    }

    /// One element with the same attribute `n` times, and as many other attributes.
    pub fn repeated_attributes(n: usize) -> String {
        let mut source = String::from("export const e = <div");
        for index in 0..n {
            write!(source, " class={{x{index}()}} data-a{index}=\"{index}\"").unwrap();
        }
        source.push_str(" />;\n");
        source
    }

    /// `n` components, each rendering one element.
    pub fn one_element_components(n: usize) -> String {
        let mut source = String::new();
        for index in 0..n {
            writeln!(
                source,
                "export function C{index}(props) {{ return <div class={{props.c}} id=\"i{index}\" />; }}"
            )
            .unwrap();
        }
        source
    }

    /// `n` imports from one 200-character specifier.
    pub fn imports_long_specifier(n: usize) -> String {
        let specifier = format!("./{}", "segment/".repeat(25));
        let mut source = String::new();
        for index in 0..n {
            writeln!(source, "import {{ a{index} }} from \"{specifier}\";").unwrap();
        }
        source.push_str("export const all = [");
        for index in 0..n {
            write!(source, "a{index}, ").unwrap();
        }
        source.push_str("];\n");
        source
    }

    /// A left-nested `+` chain of `n` operands (one level deep, however long).
    pub fn left_plus_chain(n: usize) -> String {
        let mut source = String::from("export const q = \"a\"");
        for index in 0..n {
            write!(source, " + x{}()", index % 10).unwrap();
        }
        source.push_str(";\n");
        source
    }

    /// A right-nested `+` chain of `n` operands (`n` levels deep).
    pub fn right_plus_chain(n: usize) -> String {
        format!(
            "export const q = {}\"a\"{};\n",
            "x() + (".repeat(n),
            ")".repeat(n)
        )
    }

    /// `n` callbacks, each nested in the one before.
    pub fn nested_callbacks(n: usize) -> String {
        format!(
            "export const q = {}0{};\n",
            "f(() => ".repeat(n),
            ")".repeat(n)
        )
    }

    /// `n` top-level exported arrows.
    pub fn top_level_exports(n: usize) -> String {
        let mut source = String::new();
        for index in 0..n {
            writeln!(source, "export const x{index} = () => {index};").unwrap();
        }
        source
    }

    /// One block comment holding `n` pragma-like triggers, before a small module.
    pub fn long_comment(n: usize) -> String {
        let mut source = String::from("/*\n");
        for _ in 0..n {
            source.push_str(" * @jsxImportSource solid-js @refresh reload @jsx h eslint-disable\n");
        }
        source.push_str(" */\nexport const e = <div class={x()} />;\n");
        source
    }

    /// One object literal with `n` keys.
    pub fn object_keys(n: usize) -> String {
        let mut source = String::from("export const o = {\n");
        for index in 0..n {
            writeln!(source, "  k{index}: {index},").unwrap();
        }
        source.push_str("};\nexport const e = <div class={o.k0} />;\n");
        source
    }
}
