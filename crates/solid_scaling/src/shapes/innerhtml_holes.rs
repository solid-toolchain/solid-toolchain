use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // Static `innerHTML` markup between dynamic holes in one template: SSR's `validate` input
    // drops each opaque range from its part, every range found once (a scan of every range per
    // part would cost holes × ranges).
    construct!("innerhtml-holes", Siblings, Children, |n| items(
        n,
        "",
        |i| format!("<p innerHTML=\"<b>{i:03}</b>\" />{{s()}}")
    )),
];
