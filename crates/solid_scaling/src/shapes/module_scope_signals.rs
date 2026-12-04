use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // `solid/no-module-scope-reactive-primitive`: top-level signals, each written by its own
    // component, all rendered by one export, and one component writing a signal n times at n
    // tags (the rule reads a component's sites once, whatever its writes). The rule runs past
    // its gate only in an SSR compile's checks, which no workload runs (its own linear test is
    // in `solid_check`); here the compile workloads and the check workload's gate see them.
    construct!("module-scope-signals", Siblings, Unchecked, |n| format!(
        "{}\n{}\nexport const App = (props) => <div>{}</div>;",
        items(n, "\n", |i| format!(
            "const [a{i}, setA{i}] = createSignal({i});"
        )),
        items(n, "\n", |i| format!(
            "function C{i}(props) {{ setA{i}(props.v); return <p>{{a{i}()}}</p>; }}"
        )),
        items(n, "", |i| format!("<C{i} v={{props.v}} />"))
    )),
    construct!(
        "module-scope-signal-writes",
        Siblings,
        Unchecked,
        |n| format!(
            "const [a, setA] = createSignal(0);\nfunction Child(props) {{ {} return <p />; }}\nexport const App = (props) => <div>{}</div>;",
            items(n, " ", |i| format!("setA(props.v{i});")),
            items(n, "", |_| "<Child v={props.v} />".to_owned())
        )
    ),
];
