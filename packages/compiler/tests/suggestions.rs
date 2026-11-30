//! Fix suggestions on compile errors (ARCHITECTURE.md D5): each suggestion's edits, applied to
//! the input, give code that compiles without that diagnostic, in every web mode; where no edit
//! is known to be correct there is no suggestion.

use solidjs_compiler::{CompileOptions, Generate, compile};

fn modes() -> Vec<CompileOptions> {
    [Generate::Dom, Generate::Ssr, Generate::Universal]
        .into_iter()
        .map(|generate| CompileOptions {
            filename: Some("input.tsx".into()),
            generate,
            ..CompileOptions::default()
        })
        .collect()
}

/// The error `source` compiles to under `options`, which must have code `code`.
fn error(source: &str, options: &CompileOptions, code: &str) -> solidjs_compiler::Diagnostic {
    let error = compile(source, options).expect_err(source);
    let diagnostic = error.diagnostic().expect("a compiler diagnostic").clone();
    assert_eq!(diagnostic.code, code, "{source}: {}", diagnostic.message);
    assert_eq!(error.code(), Some(code));
    diagnostic
}

/// Every suggestion of the error is applied alone and compiles (in every mode).
fn fixed(source: &str, code: &str, expected: &[&str]) {
    for options in modes() {
        let diagnostic = error(source, &options, code);
        let fixes: Vec<String> = diagnostic
            .suggestions
            .iter()
            .map(|suggestion| suggestion.apply(source))
            .collect();
        assert_eq!(fixes, expected, "{source}");
        for fix in &fixes {
            if let Err(error) = compile(fix, &options) {
                panic!("{fix}\n  does not compile: {}", error.message());
            }
        }
    }
}

/// The error has no suggestion.
fn unfixed(source: &str, code: &str) {
    for options in modes() {
        let diagnostic = error(source, &options, code);
        assert!(
            diagnostic.suggestions.is_empty(),
            "{source}: {diagnostic:?}"
        );
    }
}

#[test]
fn an_optional_component_ref_becomes_a_callback_ref() {
    fixed(
        "const v = <C ref={a?.[k]} />;",
        "solid/ref-optional-target",
        &[
            "const v = <C ref={(el) => { const target = a; if (target != null) target[k] = el; }} />;",
        ],
    );
    fixed(
        "const v = <C ref={a.b?.c} />;",
        "solid/ref-optional-target",
        &[
            "const v = <C ref={(el) => { const target = a.b; if (target != null) target.c = el; }} />;",
        ],
    );
    fixed(
        "const v = <C ref={a?.b.c} />;",
        "solid/ref-optional-target",
        &[
            "const v = <C ref={(el) => { const target = a?.b; if (target != null) target.c = el; }} />;",
        ],
    );
    // Through TypeScript's wrappers; the object keeps its meaning in parentheses.
    fixed(
        "const v = <C ref={(x, y)?.[k]!} />;",
        "solid/ref-optional-target",
        &[
            "const v = <C ref={(el) => { const target = (x, y); if (target != null) target[k] = el; }} />;",
        ],
    );
    // Names the chain spells are not used.
    fixed(
        "const v = <C ref={el?.[target]} />;",
        "solid/ref-optional-target",
        &[
            "const v = <C ref={(element) => { const owner = el; if (owner != null) owner[target] = element; }} />;",
        ],
    );
}

#[test]
fn an_optional_call_ref_has_no_fix() {
    unfixed("const v = <C ref={a?.()} />;", "solid/ref-optional-target");
}

#[test]
fn an_export_in_a_block_loses_its_export() {
    let code = "solid/module-declaration-position";
    fixed(
        "function f() {\n  export const x = 1;\n  return <div>{x}</div>;\n}",
        code,
        &["function f() {\n  const x = 1;\n  return <div>{x}</div>;\n}"],
    );
    fixed(
        "{ export function g() {} }\nconst v = <div />;",
        code,
        &["{ function g() {} }\nconst v = <div />;"],
    );
    // The fuzz probe `dom-export-in-block-spans.tsx`, with the source's spans.
    fixed(
        "{export const o=1}\nconst v = <div />;",
        code,
        &["{const o=1}\nconst v = <div />;"],
    );
    // What else an export says has no local form.
    unfixed(
        "function f() { export default 1; }\nconst v = <div />;",
        code,
    );
    unfixed("function f() { export { a }; }\nconst v = <div />;", code);
}

#[test]
fn an_import_in_a_block_moves_to_the_module_top() {
    let code = "solid/module-declaration-position";
    fixed(
        "\"use client\";\nconst v = <div />;\nfunction f() {\n  import y from \"y\";\n  return y;\n}",
        code,
        &[
            "\"use client\";\nimport y from \"y\";\nconst v = <div />;\nfunction f() {\n  \n  return y;\n}",
        ],
    );
    // In a branch's body an empty statement keeps the branch.
    fixed(
        "const v = <div />;\nif (c) import \"z\";\nnext();",
        code,
        &["import \"z\";\nconst v = <div />;\nif (c) ;\nnext();"],
    );
    // Another binding of the name would collide or change what a reference reads.
    unfixed(
        "const y = 1;\nfunction f() { import y from \"y\"; }\nconst v = <div />;",
        code,
    );
    unfixed(
        "function g(y) {}\nfunction f() { import { y } from \"y\"; }\nconst v = <div />;",
        code,
    );
}

/// The member-tag error (`<class.v />`) and SSR's option-value error have no mechanical fix:
/// nothing can be named `class`, and JSX an option's value needs has no non-JSX spelling.
#[test]
fn errors_without_a_known_fix_have_no_suggestion() {
    unfixed("const v = <class.v />;", "solid/parse");
    let options = CompileOptions {
        filename: Some("input.tsx".into()),
        generate: Generate::Ssr,
        ..CompileOptions::default()
    };
    let diagnostic = error(
        "const v = <option value={<b />} />;",
        &options,
        "solid/option-value-jsx",
    );
    assert!(diagnostic.suggestions.is_empty());
}
