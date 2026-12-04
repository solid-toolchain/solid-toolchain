use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // One rendered component that writes n members of its props: the component is walked
    // once, into the statements that hold a write (a walk per write would cost n × n).
    construct!("prop-writes", References, Unchecked, |n| format!(
        "function Child(props) {{\n{}\nreturn <b>{{props.v0}}</b>;\n}}\nexport const App = () => <Child v0={{s()}} />;",
        items(n, "\n", |i| format!("props.v{i} = {i};"))
    )),
    // n rendered components, each writing its props once: each component's candidates come
    // from its own props' uses, and only its own code is walked.
    construct!("prop-write-components", Siblings, Unchecked, |n| format!(
        "{}\nexport const App = () => <>{}</>;",
        items(n, "\n", |i| format!(
            "function C{i}(props) {{\nprops.v = {i};\nreturn <b>{{props.v}}</b>;\n}}"
        )),
        items(n, "", |i| format!("<C{i} v={{s()}} />"))
    )),
];
