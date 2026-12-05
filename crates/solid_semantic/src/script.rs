//! Whether a file may be a classic script rather than a module: it has no `import` and no
//! `export` (TypeScript's `import x = require(...)` and `export =` count as either). In a
//! classic script the top-level `var`, `let`, `const`, functions and classes are global, so
//! another script may read or assign them. A dynamic `import()` is not module syntax:
//! `function f() { import("x"); }` may be a script. This is the one definition: the project host
//! computes it when it processes a file's text (`solid_project`'s `Parsed::script`, read by
//! `Project::is_script`), the constants and `no-unassigned-vars` read it.
//!
//! `import.meta` and a top-level `await` also make a file a module; they are not looked for, so
//! such a file is taken for a possible script: a rule then only reports less.
//!
//! What the compile makes of a possible script is another question ([`compiled_module`]): Solid's
//! JSX transform compiles a native element into a call of a runtime helper it imports, so its
//! output is an ES module. The constants read it (and through them every reader of
//! `CheckCx::values`); the other readers keep the text's answer.

use oxc_ast::CommentKind;
use oxc_ast::ast::{Program, Statement};
use oxc_semantic::Scoping;
use oxc_span::{FileExtension, SourceType};

/// Whether `program` has no module syntax (see the module documentation).
pub fn is_script(program: &Program<'_>) -> bool {
    !program.body.iter().any(|statement| {
        statement.is_module_declaration()
            || matches!(statement, Statement::TSImportEqualsDeclaration(_))
    })
}

/// Whether Solid's JSX transform turns a possible classic script ([`is_script`]) into an ES
/// module, run as one: strict, with a scope of its own. The premise is the transform's default
/// parse, Babel's `sourceType: "module"`; a configuration that parses it as `"script"` or
/// `"unambiguous"` is outside it.
///
/// - `solid_jsx`: the transform compiles the module's JSX: a `.jsx` or `.tsx` file
///   ([`jsx_file`]: what Solid's Vite plugin compiles by default; not a `.js` file a tool parses
///   with JSX, which another transform may compile, nor a source with no path) under a check
///   host's premise (`calls::Host::SOLID`), unless a `@jsx…` pragma names another transform.
/// - `native`: the module holds a native element (`<div>`, not a component's tag:
///   [`crate::jsx::is_component_tag`]). In every generate mode (dom, ssr, universal, dynamic,
///   hydratable or not, dev or not) Solid 2.0.4's transform compiles one into a helper it imports
///   (`template`, `ssr`, `createElement`). Not a component's: the server build calls it inline
///   (`Comp({})`, no import), nor a fragment's (`<>text</>` is `"text"`).
/// - `script_only`: the tree was built for a script, and the module's differs: the scopes (a
///   `with` statement; a plain function declared in a block of sloppy code, which Annex B also
///   binds in its function) or the grammar itself ([`read_apart`]). Nothing is claimed.
pub fn compiled_module(solid_jsx: bool, native: bool, script_only: bool) -> bool {
    solid_jsx && native && !script_only
}

/// Whether `source_type` is a `.jsx` or `.tsx` file's ([`compiled_module`]'s `solid_jsx`).
pub fn jsx_file(source_type: SourceType) -> bool {
    matches!(
        source_type.extension(),
        Some(FileExtension::Jsx | FileExtension::Tsx)
    )
}

/// Whether the script grammar the tree was parsed with reads the text apart from the module
/// grammar the compile parses it with (Babel's `sourceType: "module"`), where both accept it:
///
/// - an HTML-like comment (Annex B.1.1): `<!--` starts a comment in a script, and is `<`, `!`,
///   `--` in a module (`on\n<!--y ? "a" : 0` reads `on < !--y ? "a" : 0` there); `-->` at the
///   start of a line (a module rejects it, which the native compile does not check);
/// - `await` as a top-level identifier (an unresolved reference: a binding named `await` is a
///   module's syntax error): `await + ""` is a string in a script, `0` awaited in a module.
///
/// Every other difference of the two grammars, and of sloppy and strict code, is a syntax error
/// in a module, or reads the same where the constants fold anything: `yield`, `let`, `static`,
/// `implements` and the other strict reserved words as identifiers, legacy octal literals and
/// escapes, `delete` of an identifier, `eval` or `arguments` bound, duplicate parameters, a
/// labelled or unbraced function declaration all fail the module's parse; a top-level `this`, a
/// function's `this` and `arguments` (mapped in sloppy code) and a global the code writes are
/// runtime values the constants never fold (`this`, a parameter, a global); a write sloppy code
/// ignores and strict code throws on (`undefined = 1`, a frozen object's member) leaves the
/// value the same, or is a write the constants already see.
pub fn read_apart(program: &Program<'_>, scoping: &Scoping) -> bool {
    program
        .comments
        .iter()
        .any(|comment| matches!(comment.kind, CommentKind::HtmlOpen | CommentKind::HtmlClose))
        || scoping.root_unresolved_references().contains_key("await")
}
