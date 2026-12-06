<!-- solid/require-async-server-function: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme

| `solid/require-async-server-function` | a function the server-function pass extracts under the host's directive (`CheckCx::server_functions`, `server::extracted`), not `async`, not a generator, with a `return <value>`, where every `return` of its own body gives a value that is never a Promise and that the runtime encodes for the client (`solid_semantic::serializable`, #287 P-1: literals but regular expressions, templates, unary/binary/update results, unbound `undefined`/`NaN`/`Infinity`, array literals and object literals of data properties (no method, getter, setter, spread, computed or `__proto__` key; no `then` key at the top) over those, `&&`/`\|\|`/`??`/`? :`/`,` over those, no top-level string, template or `+` chain whose literal text (through substitutions, branches, `,` and array elements; parts an allow-list) holds a lone surrogate or may start the string with U+FEFF (the client reads it as UTF-8), and inside a literal a parameter the module cannot have changed: a strict module with no direct `eval`, plain, no default, no `arguments`, no pattern or rest in the list, every parameter (rich arguments keep identity) never written, every reference returned or an operand of a primitive operator or a test); only where TypeScript has no expected return type to check the `return`s against (a declaration or a variable's direct initializer, no return or variable type, no overloads, no JSDoc type tag in the module); nothing where the module writes a conversion the result's encoding runs (F4 `intrinsics`: a built-in prototype written through, `join`, or a member named `toString`/`valueOf`/`toJSON`, any receiver); nothing where a redirect of Solid's packages may apply (`CheckCx::solid_host`); in server-only code too ([`docs/rules/require-async-server-function.md`](../../docs/rules/require-async-server-function.md)) | none |

## check-readme-facts

- `require-async-server-function`: the pass's sites (`server_functions`), scoping, the host (`solid_host`), the returned values' encoding (`solid_semantic::serializable`), the functions reading `arguments` (`reads_arguments`), F4 (`intrinsics`, for every report: no built-in prototype, `join`, or member named `toString`/`valueOf`/`toJSON` written).

## compiler-readme

| `solid/require-async-server-function` | a `"use server"` function the server-function pass extracts that is not `async` while every `return` gives a value that is never a Promise and that the runtime can send (a literal, a template, an operator's result, an array or plain object literal of those or of unchanged parameters; not a function, method, getter or symbol, whose encoding makes the client's call reject): with the default server-function runtime a client call returns a Promise of that value, while the server's in-process call returns the value itself; only a function declaration or a variable's direct initializer with no return or variable type, overloads or JSDoc type tags (no expected return type for TypeScript to check); not a module-level `"use server"` file; no fix (see `docs/rules/require-async-server-function.md`) |

## architecture

- `solid/require-async-server-function`: a function the server-function pass extracts
  (`server::extracted`, the slot `CheckCx::server_functions`), not `async`, whose every
  `return` gives a value that is never a Promise and that the runtime encodes
  (`solid_semantic::serializable`; syntax only, no types), where TypeScript has
  no expected return type to check them against; the message states the client's call under
  the default runtime only (`docs/rules/require-async-server-function.md`).

## lint-design-status

✅ shipped, narrowed to what is always true: an extracted server function, not `async`, every `return` a value that is never a Promise, with no expected return type TypeScript checks; the message names the default runtime and the client's call only ([`docs/rules/require-async-server-function.md`](rules/require-async-server-function.md))

## lint-design-plan

returns of unknown type (types), module-level `"use server"`, inline arguments and annotated functions (follow-up)

## lint-comparison

- [`require-async-server-function`](../rules/require-async-server-function.md): narrowed to returns that are never a Promise; held to Solid 2.0.4's server-function runtime, report only
