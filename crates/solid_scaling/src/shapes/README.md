# Added constructs

One file per new construct (or per rule's set of constructs), so that two PRs adding constructs
never edit the same lines: `src/shapes/<name>.rs` holding

```rust
use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    construct!("my-construct", Siblings, Statements, |n| items(n, "\n", |i| format!("f{i}();"))),
];
```

`build.rs` declares every file here as a module of `shapes` and `shapes::all()` chains their
constructs after `shapes.rs`'s own `CONSTRUCTS`, in file name order; nothing else lists them.
`cargo fmt` does not reach these files (their modules are declared by generated code):
`tests/construct_files.rs` checks them with `rustfmt --check`, and
`SOLID_FORMAT_SHAPES=1 cargo test -p solid_scaling --test construct_files` formats them.
