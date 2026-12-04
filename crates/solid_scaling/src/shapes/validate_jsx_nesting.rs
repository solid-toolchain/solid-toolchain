use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // `solid/validate-jsx-nesting`: many templates the web compiles refuse, each its own root
    // (misnested in every mode, refused by the DOM alone, held by an attribute, valid), each a
    // per-mode verdict, an intersection lookup and a report; and one template whose markup and
    // message grow with its refused children.
    construct!("misnested-templates", Siblings, Module, |n| items(
        n,
        "\n",
        |i| match i % 4 {
            0 => format!("export const p{i} = <p><div>{{s()}}</div></p>;"),
            1 => format!("export const t{i} = <table><tr><td>{i}</td></tr></table>;"),
            2 => format!("export const x{i} = <textarea>{{s()}}{{K}}</textarea>;"),
            _ => format!("export const i{i} = <table><input type=\"hidden\" /></table>;"),
        }
    )),
    construct!("misnested-children", Siblings, Module, |n| format!(
        "export const A = <section>{}</section>;",
        items(n, "", |i| format!("<p><div>{i}</div></p>"))
    )),
];
