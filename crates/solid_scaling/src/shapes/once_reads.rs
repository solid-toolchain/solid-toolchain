use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // #385 R2: one local component calling n methods of its props in setup and reading `id` in
    // `onSettled`, rendered by n tags each passing a snapshot and an inert arrow: each snapshot's
    // use asks `CheckCx::read_once_by_receiver`, whose key-independent part (the n methods'
    // `inert_method`) is asked once per component, not once per use.
    construct!("once-reader-tags", Siblings, Module, |n| format!(
        "import {{ createSignal, onSettled }} from \"solid-js\";\nfunction B(props) {{ {} onSettled(() => console.log(props.id)); return null; }}\nfunction G(props) {{ const id = props.h; return <div>{}</div>; }}\nexport const App = () => {{ const [h, setH] = createSignal(\"a\"); setTimeout(() => setH(\"b\")); return <G h={{h()}} />; }};",
        items(n, " ", |i| format!("props.f{i}();")),
        items(n, "", |i| format!("<B id={{id}} f{i}={{() => {i}}} />"))
    )),
];
