use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // `solid/no-boolean-enumerated-attribute`: every report's shape side by side (`true` bare,
    // `false` on an `<img>`), a dynamic value and a keyword, each a candidate that asks the mode
    // facts and the render facts' writers per mode (one hash lookup each).
    construct!("draggable-elements", Siblings, Children, |n| items(
        n,
        "",
        |i| match i % 4 {
            0 => format!("<span draggable title=\"{i:03}\">a</span>"),
            1 => "<img draggable={false} />".to_owned(),
            2 => "<span draggable={s()}>b</span>".to_owned(),
            _ => "<div draggable=\"true\" />".to_owned(),
        }
    )),
    // `solid/no-boolean-enumerated-attribute`: one element with n `draggable`s, each a
    // candidate whose writers (repeated: no winner) are one lookup, never a scan of the others.
    construct!("repeated-draggable", Siblings, Attributes, |n| items(
        n,
        " ",
        |i| if i % 2 == 0 {
            "draggable".to_owned()
        } else {
            "draggable={true}".to_owned()
        }
    )),
];
