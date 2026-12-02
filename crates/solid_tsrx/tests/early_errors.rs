//! A TSRX module gets the `arguments`/`super` early errors a TSX one does
//! (`solid_syntax::early_errors`): a parse error, not a tree.

use oxc_allocator::Allocator;

fn lowered(source: &str) -> Result<(), (String, String)> {
    let allocator = Allocator::default();
    solid_tsrx::lower_module(
        &allocator,
        source,
        Some("/app/entry.tsrx"),
        solid_tsrx::DEFAULT_MODULE_NAME,
    )
    .map(|_| ())
    .map_err(|error| (error.code.to_owned(), error.message))
}

#[test]
fn arguments_in_a_field_and_super_outside_a_member_are_parse_errors() {
    assert_eq!(
        lowered("export class C { f = () => arguments.length; }"),
        Err((
            "solid/parse".into(),
            "'arguments' is not allowed in class field initializer".into()
        ))
    );
    assert_eq!(
        lowered("export const f = async () => { \"use server\"; return super.x; };"),
        Err((
            "solid/parse".into(),
            "'super' can only be referenced in members of derived classes or object literal expressions."
                .into()
        ))
    );
    assert_eq!(
        lowered("export class C extends Object { m() { return super.x; } }"),
        Ok(())
    );
}
