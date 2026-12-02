//! Whether a file may be a classic script rather than a module: it has no `import` and no
//! `export` (TypeScript's `import x = require(...)` and `export =` count as either). In a
//! classic script the top-level `var`, `let`, `const`, functions and classes are global, so
//! another script may read or assign them. The project host's notion (`solid_project`'s
//! `Project::is_script`, from the graph and the summary) is the same, read from one file.
//!
//! `import.meta` and a top-level `await` also make a file a module; they are not looked for, so
//! such a file is taken for a possible script: a rule then only reports less.

use oxc_ast::ast::{Program, Statement};

/// Whether `program` has no module syntax (see the module documentation).
pub fn is_script(program: &Program<'_>) -> bool {
    !program.body.iter().any(|statement| {
        statement.is_module_declaration()
            || matches!(statement, Statement::TSImportEqualsDeclaration(_))
    })
}
