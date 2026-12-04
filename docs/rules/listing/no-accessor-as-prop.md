<!-- solid/no-accessor-as-prop: its entries in the generated rule lists (docs/rules/README.md, "Rule lists"). -->

## check-readme-decisions

| `no-accessor-as-prop` (`solid_project`) | a local accessor from Solid's primitives | its own by-name walk of the declarations | `Origins::accessor`, shared |
| `no-accessor-as-prop` | a local binding that is no accessor | always asked (`Ask::Accessor`) | `Origins::accessor` = no: nothing asked |
| `no-accessor-as-prop` | an import that is no accessor | summary kinds; `function`/`unknown` asked | a `function` export the summary marks `plain`: nothing asked |
| `no-accessor-as-prop` | which attributes TypeScript checks | the attribute's name (`Typing`) and the file's dialect (`TypeScope`) | kept (D12: Solid's JSX types, decided without asking) |

## check-readme-facts

- `no-accessor-as-prop`: imports, origins, summaries (kinds, `plain`), types for a binding neither knows.

## lint-design-status

✅ shipped (renamed from `uncalled-signal`; scoped to what TypeScript accepts, D12)

## lint-design-plan

done

## lint-comparison

- [`no-accessor-as-prop`](../rules/no-accessor-as-prop.md): the rename and the TypeScript scope
