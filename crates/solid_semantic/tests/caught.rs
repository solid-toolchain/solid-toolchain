//! Caught locally (`solid_semantic::caught`, research gaps-server-rules F, ruling T): each
//! `"@key"` string literal is a marked node, answered `C` (a `try` of its own function handles
//! a throw there) or `.` (not). `solid_equiv`'s `server_dom` runs the server-function shapes on
//! Node.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::caught::Caught;

/// Each marked key's answer, `key C` or `key .`, in source order.
fn marks(source: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("parses");
    let caught = Caught::find(&module.program);
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(offset) = source[at..].find("\"@") {
        let start = at + offset;
        let end = source[start + 1..].find('"').unwrap() + start + 2;
        let key = &source[start + 2..end - 1];
        let answer = if caught.at(start as u32) { 'C' } else { '.' };
        found.push(format!("{key} {answer}"));
        at = end;
    }
    found
}

const CASES: &[(&str, &[&str])] = &[
    ("try { \"@a\"; } catch {}", &["a C"]),
    ("try { \"@a\"; } catch (e) {}", &["a C"]),
    (
        "\"@a\"; try { \"@b\"; } catch {} \"@c\";",
        &["a .", "b C", "c ."],
    ),
    // A `catch` that rethrows on every path does not handle it.
    ("try { \"@a\"; } catch (e) { throw e; }", &["a ."]),
    (
        "try { \"@a\"; } catch (e) { log(e); const x = 1; throw e; }",
        &["a ."],
    ),
    ("try { \"@a\"; } catch ({ a }) { throw a; }", &["a ."]),
    // One that may not: taken for handling.
    ("try { \"@a\"; } catch (e) { if (x) throw e; }", &["a C"]),
    (
        "function f() { try { \"@a\"; } catch (e) { if (x) return; throw e; } }",
        &["a C"],
    ),
    ("try { \"@a\"; } catch (e) { log(e); }", &["a C"]),
    // A `finally` keeps the throw unless it jumps.
    ("try { \"@a\"; } finally { cleanup(); }", &["a ."]),
    ("try { \"@a\"; } finally { throw 1; }", &["a ."]),
    (
        "function f() { try { \"@a\"; } finally { return 1; } }",
        &["a C"],
    ),
    ("l: try { \"@a\"; } finally { break l; }", &["a C"]),
    (
        "function f() { try { \"@a\"; } catch (e) { throw e; } finally { return 1; } }",
        &["a C"],
    ),
    // Not in the block: the handler and the finalizer.
    (
        "try {} catch { \"@a\"; } finally { \"@b\"; }",
        &["a .", "b ."],
    ),
    // A `finally` that jumps also discards a throw from the handler (review of #266's facts,
    // C1), its parameter's pattern included; one that does not, never.
    (
        "function f() { try { throw 0; } catch ({ a = \"@a\" }) { \"@b\"; } finally { return 1; } }",
        &["a C", "b C"],
    ),
    (
        "function f() { try {} catch { \"@a\"; } finally { void 0; } }",
        &["a ."],
    ),
    (
        "function f() { try {} catch { \"@a\"; } finally { \"@b\"; return 1; } }",
        &["a C", "b ."],
    ),
    // Nested: the outer `try` of the same function.
    (
        "try { try { \"@a\"; } catch (e) { throw e; } } catch {}",
        &["a C"],
    ),
    ("try { try { \"@a\"; } finally {} } catch {}", &["a C"]),
    ("try { if (x) { for (;;) { \"@a\"; } } } catch {}", &["a C"]),
    // A function boundary: the callee's throw is its own.
    ("try { (() => \"@a\")(); } catch {}", &["a ."]),
    ("try { function g() { \"@a\"; } g(); } catch {}", &["a ."]),
    (
        "try { const o = { get x() { return \"@a\"; } }; } catch {}",
        &["a ."],
    ),
    ("try { f(function () { \"@a\"; }); } catch {}", &["a ."]),
    ("try { f((x = \"@a\") => x); } catch {}", &["a ."]),
    ("function g() { \"@a\"; } try { g(); } catch {}", &["a ."]),
    // A `try` inside the function, around the node.
    ("const f = () => { try { \"@a\"; } catch {} };", &["a C"]),
    (
        "async function f() { try { await x; \"@a\"; } catch {} }",
        &["a C"],
    ),
    (
        "function* f() { try { yield 1; \"@a\"; } catch {} }",
        &["a C"],
    ),
    (
        "try { const f = () => { try { \"@a\"; } catch (e) { throw e; } }; } catch {}",
        &["a ."],
    ),
    // Classes: static blocks and fields run while the class is evaluated; instance fields at
    // each `new`.
    ("try { class A { static { \"@a\"; } } } catch {}", &["a C"]),
    ("try { class A { static x = \"@a\"; } } catch {}", &["a C"]),
    ("try { class A { x = \"@a\"; } } catch {}", &["a ."]),
    (
        "try { class A { accessor x = \"@a\"; } } catch {}",
        &["a ."],
    ),
    (
        "try { class A { static accessor x = \"@a\"; } } catch {}",
        &["a C"],
    ),
    ("try { class A { [\"@a\"]() {} } } catch {}", &["a C"]),
    ("try { class A { m() { \"@a\"; } } } catch {}", &["a ."]),
    (
        "try { class A extends (\"@a\", Object) {} } catch {}",
        &["a C"],
    ),
];

#[test]
fn caught_locally() {
    let failures: Vec<String> = CASES
        .iter()
        .filter_map(|(source, expected)| {
            let found = marks(source);
            (found != *expected)
                .then(|| format!("{source}\n  expected {expected:?}\n  found {found:?}"))
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn n_trys_each_with_reads_is_linear() {
    scaling::assert_linear(
        "Caught::find and a query per node, n trys",
        1_000,
        |n| {
            let mut source = String::new();
            for index in 0..n {
                source.push_str(&format!(
                    "function f{index}() {{ try {{ g(() => 1); x.y; }} catch {{}} z; }}\n"
                ));
            }
            source
        },
        |source: &String| {
            let allocator = Allocator::default();
            let document = Document::new(source, "probe.tsx");
            let module = solid_syntax::parse(&allocator, &document).expect("parses");
            let caught = Caught::find(&module.program);
            (0..source.len() as u32)
                .step_by(7)
                .filter(|offset| {
                    solid_kernel::work::tick();
                    caught.at(*offset)
                })
                .count()
        },
    );
}

#[test]
fn n_nested_trys_is_linear() {
    scaling::assert_linear(
        "Caught::find, n nested trys",
        100,
        |n| "try { ".repeat(n) + "x;" + &" } catch {}".repeat(n),
        |source: &String| {
            let allocator = Allocator::default();
            let document = Document::new(source, "probe.tsx");
            let module = solid_syntax::parse(&allocator, &document).expect("parses");
            Caught::find(&module.program).at(source.len() as u32 / 2)
        },
    );
}
