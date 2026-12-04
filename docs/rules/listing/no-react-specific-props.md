<!-- solid/no-react-specific-props: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-react-specific-props` | `className`, `htmlFor`, `key` on a native element the DOM or SSR output lays out | rename (unless `class`/`for` is there too); remove `key` |

## check-readme-decisions

| `no-react-specific-props` | a native element the DOM output lays out | a lowercase identifier tag (JSX's own rule), the host's output mode (`RenderConfig::dom_tag`; unknown: silent) | kept |

## check-readme-facts

- `no-react-specific-props`: the render configuration's output mode (`CheckCx::render_config`).

## compiler-readme

| `solid/no-react-specific-props` | `className`, `htmlFor` or `key` on a native element (written as plain attributes); fix: `class`, `for`, removal |

## architecture

- `solid/no-react-specific-props`: `className`/`htmlFor`/`key` on a native element the DOM or
  SSR output lays out (`universal_tag` decides: a universal renderer's elements are left
  alone); the compiler writes them as plain attributes (`setAttribute(el, "className", ...)`).

## lint-design-status

✅ shipped

## lint-design-plan

—
