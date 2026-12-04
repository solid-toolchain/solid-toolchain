<!-- Rows the generated rule lists hold for every rule (docs/rules/README.md, "Rule lists"). -->

## check-readme-decisions

| all | which functions are components | eslint-plugin-solid's syntactic rule (`ComponentFn`, in this crate) | fact: `solid_semantic::components` (`ComponentShapes`, the same rule; its `Finder` runs on the shared walk), shared with the facts API (D4 1.1 `component_shapes`, an editor's "component"). The refresh pass's registration (D4 `components`, D8 `component`) stays separate: top-level, capitalized, at most one parameter, JSX or not; neither set holds the other, and using it would change every rule's scope |
| all | server-only code | `ServerCode` (in this crate: the directive, then a fixed point over references) | fact: `solid_semantic::server::ServerOnly`, computed on demand (no `Needs` flag), with the server-function pass's own directive test (`server::has_directive`); the pass's `ServerFacts` sites are not the set (no object methods, nothing nested in an extracted function) and are not among the JSX transform's facts (`NEEDS`) |
| all | Solid's imports | `Imports`, by symbol (in this crate) | `solid_semantic::imports::Imports`, shared with `solid_project` |
