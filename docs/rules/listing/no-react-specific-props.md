<!-- solid/no-react-specific-props: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/no-react-specific-props` | `className`, `htmlFor`, `key` on a native element the DOM or SSR output lays out, where TypeScript reports no TS2322 on it (a file it does not check; elsewhere the type layer's answer) | rename (unless `class`/`for` is there too); remove `key` |

## check-readme-decisions

| `no-react-specific-props` | a native element the DOM output lays out | a lowercase identifier tag (JSX's own rule), the host's output mode (`RenderConfig::dom_tag`; unknown: silent) | kept |
| `no-react-specific-props` | TypeScript does not report the attribute | every file | the coverage gate (`report_where_accepted`, TS2322 at the attribute): a file TypeScript does not check at once; a checked one only on the type layer's no (Solid 2.0.4's JSX types declare none of the three) |

## check-readme-facts

- `no-react-specific-props`: the render configuration's output mode (`CheckCx::render_config`); the coverage fact (`type_scope`) and types (`Ask::Rejected`, the gate form) for each report.

## compiler-readme

| `solid/no-react-specific-props` | `className`, `htmlFor` or `key` on a native element (written as plain attributes); fix: `class`, `for`, removal |

## architecture

- `solid/no-react-specific-props`: `className`/`htmlFor`/`key` on a native element the DOM or
  SSR output lays out (`universal_tag` decides: a universal renderer's elements are left
  alone); the compiler writes them as plain attributes (`setAttribute(el, "className", ...)`).
  Reported only where TypeScript does not already report TS2322 on the attribute (Solid's JSX
  types declare none of them): a file it does not check, or the type layer's no.

## lint-design-status

✅ shipped

## lint-design-plan

—
