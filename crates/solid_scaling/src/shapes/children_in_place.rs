use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // #118: n local components, each inserting its children in place, each rendered once with
    // a `.map` child `solid/prefer-for` fixes: the fact is one walk of the module and one proof
    // per component, each candidate's answer a binary search, not a walk per candidate.
    construct!(
        "children-in-place-components",
        Siblings,
        Module,
        |n| format!(
            "{}\nexport const App = () => <div>{}</div>;",
            items(n, "\n", |i| format!(
                "function B{i}(props) {{ return <div class=\"b\"><b>{{props.t}}</b>{{props.children}}</div>; }}"
            )),
            items(n, "", |i| format!(
                "<B{i} t=\"{i}\">{{Array.from(xs).map((v) => <i>{{v}}</i>)}}</B{i}>"
            ))
        )
    ),
    // n components, each inserting its children as the next one's: proofs are memoized and
    // stop at `MAX_HOPS` components, not a walk of the chain per component.
    construct!("children-in-place-chain", Siblings, Module, |n| format!(
        "function C0(props) {{ return <div>{{props.children}}</div>; }}\n{}\nexport const App = () => <div>{}</div>;",
        items(n, "\n", |i| format!(
            "function C{}(props) {{ return <C{i}>{{props.children}}</C{i}>; }}",
            i + 1
        )),
        items(n, "", |i| format!(
            "<C{i}>{{Array.from(xs).map((v) => <i>{{v}}</i>)}}</C{i}>"
        ))
    )),
    // One component reading n props, n of them its children's siblings read elsewhere: one
    // pass over the keys it reads per proof (a short list per function), not per candidate.
    construct!("children-in-place-props", Siblings, Module, |n| format!(
        "function B(props) {{ return <div>{}{{props.children}}</div>; }}\nexport const App = () => <B>{{Array.from(xs).map((v) => <i>{{v}}</i>)}}</B>;",
        items(n, "", |i| format!("<b>{{props.p{i}}}</b>"))
    )),
];
