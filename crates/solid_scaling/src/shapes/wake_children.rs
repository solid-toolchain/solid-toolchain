use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // M14 W-a: local wrappers, each returning its `props.children`, nested n / 4 deep (every
    // size under the facts' depth gate, which a `Nesting` shape is past): each tag wakes the
    // next one's (the memo's write is a report of a rule filtered on `executes`, so the check
    // asks the fact). The excused walk is cached per tag, the steps before a tag in its holder are
    // one prefix per holder, and each woken tag's holder is followed once, not a rescan of the
    // holder per level.
    construct!("wake-children-wrappers", Siblings, Module, |n| {
        let depth = n / 4;
        format!(
            "{}\nexport const App = () => <div>{}<p />{}</div>;\nexport const m = createMemo(() => {{ setS(1); return 1; }});",
            items(depth, "\n", |i| format!(
                "function W{i}(props) {{ return props.children; }}"
            )),
            items(depth, "", |i| format!("<W{i}>")),
            items(depth, "", |i| format!("</W{}>", depth - 1 - i))
        )
    }),
    // The same, one wrapper nested n / 4 deep: one component, every tag of which wakes.
    construct!("wake-children-one-wrapper", Siblings, Module, |n| {
        let depth = n / 4;
        format!(
            "function W(props) {{ return props.children; }}\nexport const App = () => <div>{}<p />{}</div>;\nexport const m = createMemo(() => {{ setS(1); return 1; }});",
            "<W>".repeat(depth),
            "</W>".repeat(depth)
        )
    }),
];
