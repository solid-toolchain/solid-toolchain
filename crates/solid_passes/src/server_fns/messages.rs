//! The errors' wording. Each starts with `file:line:column` (1-based line, 1-based UTF-16
//! column) of what it is about.

use solid_kernel::location::line_column;
use solid_semantic::server::{
    BroadcastError, CaptureError, Implicit, ServerError, UnsupportedExport, UnsupportedReason,
    hygiene::{Reason, Unobservable},
};

/// `file:line:column` for a byte offset.
fn at(source: &str, filename: &str, offset: u32) -> String {
    let (line, column) = line_column(source, offset);
    format!("{filename}:{line}:{}", column + 1)
}

pub(super) fn error(error: &ServerError, source: &str, filename: &str, directive: &str) -> String {
    match error {
        ServerError::Capture(error) => capture(error, source, filename, directive),
        ServerError::Broadcast(error) => broadcast(error, source, filename),
        ServerError::Export(export) => unsupported_export(export, source, filename, directive),
        ServerError::Unobservable(unobservable) => {
            unobservable_change(unobservable, source, filename)
        }
    }
}

/// A binding the pass would add or a declaration it would move, that code could tell apart
/// from the source: the pass bails rather than model what that code does.
fn unobservable_change(unobservable: &Unobservable, source: &str, filename: &str) -> String {
    let at = at(source, filename, unobservable.span.start);
    match &unobservable.reason {
        Reason::Script => format!(
            "{at}: server functions cannot be compiled in a classic script: this file has no \
             `import` or `export` (or is CommonJS), so it is a script (sloppy, unless it says \
             \"use strict\"), and the compiled file imports the server-function runtime, which \
             makes it an ES module: strict, with a scope of its own, where a function declared as \
             an `if` body or under a label is a syntax error. Make the file an ES module \
             (`export {{}};` does), as a bundler such as Vite already reads it."
        ),
        Reason::Eval => format!(
            "{at}: server functions cannot be compiled in a module that refers to `eval`: \
             extracting them adds bindings to the module and turns a server function's own \
             declaration into a `const` (a `let` when the module assigns it), and a direct \
             `eval` reads and writes bindings by names no identifier spells. Move the code that refers to `eval` to another module."
        ),
        Reason::With => format!(
            "{at}: server functions cannot be compiled in a module that uses `with`: inside a \
             `with` statement a name may resolve to a property of its object, and extracting \
             server functions adds bindings to the module and moves function declarations. \
             Remove the `with` statement."
        ),
        Reason::Redeclared { name } => format!(
            "{at}: server functions cannot be compiled where their name is declared more than \
             once in one scope: `{name}` is also bound there by a parameter, a `var`, another \
             function declaration or a TypeScript namespace, and extracting it would move one \
             declaration of the name. Rename one of them."
        ),
    }
}

fn capture(error: &CaptureError, source: &str, filename: &str, directive: &str) -> String {
    match error {
        CaptureError::Binding {
            name,
            reference,
            declaration,
            declared_in_function,
        } => {
            let scope_kind = if *declared_in_function {
                "function"
            } else {
                "block"
            };
            format!(
                "{}: server functions cannot capture non-top-level variables: \
                 `{name}` is declared in an enclosing {scope_kind} (at {}). \
                 Server functions may only reference their own parameters and locals, module top-level \
                 bindings, imports, and globals.",
                at(source, filename, reference.start),
                at(source, filename, declaration.start),
            )
        }
        CaptureError::Implicit {
            name: Implicit::Arguments,
            span,
            at_module_level: true,
        } => format!(
            "{}: server functions cannot read `arguments` outside a function: this one is an \
             arrow at module level, where `arguments` does not exist, in place or where it runs. \
             Declare a rest parameter instead.",
            at(source, filename, span.start),
        ),
        CaptureError::Implicit { name, span, .. } => {
            let (implicit, explanation) = match name {
                Implicit::This => (
                    "this",
                    "where `this` is undefined. Pass the value in as a parameter instead",
                ),
                Implicit::Arguments => (
                    "arguments",
                    "where `arguments` does not exist. Declare a rest parameter instead",
                ),
                Implicit::NewTarget => (
                    "new.target",
                    "where `new.target` is a syntax error. Pass what you need from it in as a \
                     parameter instead",
                ),
                Implicit::Super => (
                    "super",
                    "where `super` is a syntax error. Read what you need from it before the call \
                     and pass it in as a parameter instead",
                ),
            };
            format!(
                "{}: server functions cannot capture `{implicit}` from an \
                 enclosing function: this one is an arrow, so it is extracted to module top level \
                 {explanation}.",
                at(source, filename, span.start),
            )
        }
        CaptureError::PrivateName { name, span } => format!(
            "{}: server functions cannot use `#{name}` of an enclosing class: this one is \
             extracted to module top level, outside the class body that declares `#{name}`, \
             where it is a syntax error. Read it before the call and pass the value in as a \
             parameter instead.",
            at(source, filename, span.start),
        ),
        CaptureError::DirectEval { span } => format!(
            "{}: server functions cannot call `eval` directly: this one sees the variables of an \
             enclosing function, class or block, which it no longer sees where it is extracted \
             to, at module top level. Pass the values in as parameters instead.",
            at(source, filename, span.start),
        ),
        CaptureError::Method { name, span } => format!(
            "{}: {}",
            at(source, filename, span.start),
            solid_semantic::server::method_message(name, directive),
        ),
    }
}

fn broadcast(error: &BroadcastError, source: &str, filename: &str) -> String {
    match error {
        BroadcastError::RequestRead { span, what } => format!(
            "{}: a broadcast() answer cannot {what}. The \
             answer is shared by every caller with the same arguments, but this \
             runs per caller, so every viewer would get the first caller's. Build \
             it from the arguments, or make the server function a generator \
             (`async function*`), which runs once for everyone.",
            at(source, filename, span.start),
        ),
        BroadcastError::AnswerRead {
            name,
            span,
            declared_at,
        } => format!(
            "{}: a broadcast() answer cannot read `{name}` from \
             its server function's body (declared at {}). \
             The answer is shared by every caller with the same arguments, but the body \
             runs per caller, so every viewer would get the first caller's. Build it from \
             the arguments in the returned expression, or make the server function a \
             generator (`async function*`), which runs once for everyone. To gate the \
             answer on it, use an early return (`if (!{name}) return null;`) instead of \
             reading it in the returned expression.",
            at(source, filename, span.start),
            at(source, filename, *declared_at),
        ),
        BroadcastError::RenderRead {
            name,
            span,
            declared_at,
        } => format!(
            "{}: a broadcast() render cannot read `{name}` from \
             its server function's body (declared at {}). \
             The render is shared by every caller with the same arguments, but the body \
             runs per caller, so it would show the first caller's value to everyone. Read \
             it inside the returned component, or pass it in as an argument.",
            at(source, filename, span.start),
            at(source, filename, *declared_at),
        ),
    }
}

/// The client build of a directive module is rebuilt from its server-function exports alone,
/// so an export the pass cannot trace would be missing from it.
fn unsupported_export(
    export: &UnsupportedExport,
    source: &str,
    filename: &str,
    directive: &str,
) -> String {
    if let UnsupportedReason::CommonJs = export.reason {
        return format!(
            "{}: a \"{directive}\" module must export its server functions as an ES module, \
             and this file exports through CommonJS (`{}`): the server-function runtime \
             registers ES module exports only, so none of its functions would be registered, \
             and the client build of this module, rebuilt from its ES module exports, would \
             export nothing. Export each server function with `export` (`export async function \
             save() {{}}`), as a bundler such as Vite reads the file anyway.",
            at(source, filename, export.span.start),
            export.name,
        );
    }
    let (clause, hint) = match &export.reason {
        UnsupportedReason::ReExport { source } => (
            format!("is re-exported from \"{source}\""),
            "Re-export it from a module without the directive.",
        ),
        UnsupportedReason::Declaration { kind } => (
            format!("is {kind} declaration"),
            "Move it to a module without the directive.",
        ),
        UnsupportedReason::NoInitializer => (
            "is declared without an initializer".to_owned(),
            "Give it an initializer, or move it to a module without the directive.",
        ),
        UnsupportedReason::DestructuringPattern => (
            "is bound by a destructuring pattern".to_owned(),
            "Export a single initialized binding instead.",
        ),
        UnsupportedReason::NotABinding => (
            "does not resolve to a top-level binding with an initializer".to_owned(),
            "Move it to a module without the directive.",
        ),
        UnsupportedReason::CommonJs => unreachable!("worded above"),
    };
    format!(
        "{}: a \"{directive}\" module can only export server \
         functions: `{name}` {clause}. The client build of this module is rebuilt from \
         its server-function exports alone, so this export would be missing from it. {hint}",
        at(source, filename, export.span.start),
        name = export.name,
    )
}
