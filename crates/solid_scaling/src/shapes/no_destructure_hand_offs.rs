use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // A component whose `const { value } = props.inbox` the rule fixes, and n calls given
    // containers (an array, a conditional, an object, a logical operand) that hold no value of
    // the props: `solid/no-destructure` walks the component once for a value handed on (#181),
    // each container explored once.
    construct!("hand-offs-calls", Siblings, Module, |n| format!(
        "function Box(props) {{\nconst {{ value }} = props.inbox;\n{}\nreturn <p>{{value}}</p>;\n}}\nexport const App = () => <Box inbox={{s()}} />;",
        items(n, "\n", |i| format!(
            "log([{i}, x ? {{ y: [y] }} : z || {i}]);"
        ))
    )),
];
