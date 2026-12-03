//! The scaling kit (FACTS2 Z), for a fact's or a rule's own tests: [`assert_linear`] counts the
//! work (`solid_kernel::work`, exact and platform-independent, never timed) at n, 2n and 4n and
//! fails on super-linear growth, by the rule of the scaling gate (`solid_scaling`: each step at
//! most 2.2×, and the second growth at most 2.2× the first); [`shapes`] is a small catalog of
//! inputs at the scale of one fact. The systematic gate over every construct, context and
//! workload is `solid_scaling` (`cargo run -p solid_scaling --release -- work`).
//!
//! `solid_kernel` with its `count-work` feature, so a crate using it lists it among its
//! dev-dependencies (`solid_kernel = { workspace = true, features = ["count-work"] }`). A crate
//! whose tests cannot depend on `solid_check` includes it by path
//! (`#[path = "../../solid_check/tests/support/scaling.rs"] mod scaling;`).

#![allow(dead_code)]

/// The largest ratio a linear case shows (`solid_scaling::MAX_RATIO`).
pub const MAX_RATIO: f64 = 2.2;

/// The work at n, 2n and 4n ([`assert_linear`]), for a cost table.
#[derive(Clone, Copy, Debug)]
pub struct Scaling {
    pub n: usize,
    pub counts: [u64; 3],
}

impl Scaling {
    /// `W(2n) / W(n)`, `W(4n) / W(2n)`, `(W(4n) − W(2n)) / (W(2n) − W(n))`.
    pub fn ratios(&self) -> [f64; 3] {
        let [a, b, c] = self.counts.map(|count| count as f64);
        [b / a.max(1.0), c / b.max(1.0), (c - b) / (b - a).max(1.0)]
    }

    fn linear(&self) -> bool {
        self.ratios().into_iter().all(|ratio| ratio <= MAX_RATIO)
    }
}

impl std::fmt::Display for Scaling {
    /// One row of a cost table: `n | W(n) | W(2n) | W(4n) | ratios`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [first, second, marginal] = self.ratios();
        write!(
            f,
            "{} | {} | {} | {} | {first:.2} {second:.2} {marginal:.2}",
            self.n, self.counts[0], self.counts[1], self.counts[2]
        )
    }
}

/// Asserts that `measure` does linear work on `prepare`'s inputs of size `n`, `2n` and `4n`
/// (each input built outside the count). Prints the row (`scaling: name | …`) on stderr and
/// returns it.
pub fn assert_linear<I, T>(
    name: &str,
    n: usize,
    prepare: impl Fn(usize) -> I,
    mut measure: impl FnMut(&I) -> T,
) -> Scaling {
    const {
        assert!(
            solid_kernel::work::COUNTS,
            "solid_kernel's count-work feature is off: list it among the dev-dependencies"
        );
    }
    let counts = [n, 2 * n, 4 * n].map(|size| {
        let input = prepare(size);
        solid_kernel::work::counted(|| std::hint::black_box(measure(&input))).0
    });
    let scaling = Scaling { n, counts };
    eprintln!("scaling: {name} | {scaling}");
    assert!(
        counts[0] > 0,
        "{name}: no work counted (an uninstrumented walk counts nothing: solid_kernel::work)"
    );
    assert!(
        scaling.linear(),
        "{name} is super-linear: n | W(n) | W(2n) | W(4n) | ratios = {scaling} (at most {MAX_RATIO})"
    );
    scaling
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
