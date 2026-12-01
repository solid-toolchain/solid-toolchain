//! `textDocument/prepareRename` and `textDocument/rename`, for the one case TypeScript cannot
//! answer: a `.tsrx` binding read by a shorthand attribute (`{title}`), whose rename must write
//! the attribute out (`title={label}`). The content mapper declines TypeScript's rename on
//! exactly these bindings and this server answers it; both read
//! `solid_frontend::rename::renamable`, so for any position exactly one of the two servers
//! offers a rename (README, *Rename*). Everywhere else (every `.tsx`/`.ts` file, every other
//! `.tsrx` binding, a prop, a component, an export) the answer is `null` and TypeScript's
//! rename stands.

use std::sync::Arc;

use oxc_span::Span;
use solid_frontend::{Language, LoadOptions};
use solid_kernel::Edit;

/// The renamable bindings of one text, built once per document version.
#[derive(Debug, Default)]
pub struct Renames {
    #[cfg(feature = "tsrx")]
    bindings: Vec<solid_frontend::rename::Renamable>,
}

impl Renames {
    /// Whether the file at `path` can have any (a `.tsrx` file): nothing else is loaded.
    pub fn applies(path: &str) -> bool {
        cfg!(feature = "tsrx") && Language::of(path) == Ok(Language::Tsrx)
    }

    /// The renamable bindings of `text`, the text of `path` (none when it does not load).
    pub fn of(path: &str, text: &str) -> Arc<Self> {
        #[cfg(feature = "tsrx")]
        {
            let allocator = oxc_allocator::Allocator::default();
            let options = LoadOptions::default().tsrx(true);
            let bindings = solid_frontend::load(&allocator, path, text, &options)
                .map(|front| solid_frontend::rename::renamable(&front))
                .unwrap_or_default();
            Arc::new(Renames { bindings })
        }
        #[cfg(not(feature = "tsrx"))]
        {
            let _ = (path, text, LoadOptions::default());
            Arc::new(Renames::default())
        }
    }

    /// The identifier at `offset` if its binding's rename is this server's.
    pub fn at(&self, offset: u32) -> Option<Span> {
        #[cfg(feature = "tsrx")]
        {
            self.bindings.iter().find_map(|binding| binding.at(offset))
        }
        #[cfg(not(feature = "tsrx"))]
        {
            let _ = offset;
            None
        }
    }

    /// The edits renaming the binding at `offset` to `new`: `None` when its rename is not this
    /// server's, an error when `new` is not an identifier a binding can take.
    pub fn edits(&self, offset: u32, new: &str) -> Option<Result<Vec<Edit>, String>> {
        #[cfg(feature = "tsrx")]
        {
            let binding = self
                .bindings
                .iter()
                .find(|binding| binding.at(offset).is_some())?;
            if !valid_name(new) {
                return Some(Err(format!("`{new}` is not a valid identifier")));
            }
            Some(Ok(binding.edits(new)))
        }
        #[cfg(not(feature = "tsrx"))]
        {
            let _ = (offset, new);
            None
        }
    }
}

/// An identifier that is not a reserved word (a binding can be renamed to it).
pub fn valid_name(name: &str) -> bool {
    oxc_syntax::identifier::is_identifier_name(name)
        && !oxc_syntax::keyword::is_reserved_keyword(name)
        && !matches!(name, "arguments" | "eval")
}
