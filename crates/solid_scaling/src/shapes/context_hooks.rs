use super::*;

pub(super) static CONSTRUCTS: &[Construct] = &[
    // Ruling UC's summaries and questions (`solid_project::query::ConstantQuery::provided_hook`):
    // `n` modules each call a context hook imported through a chain of three barrels
    // (`export *`) before a single-argument effect, whose rule opts in to the hook's premise
    // and asks whether the call runs; the provider's module imports the context through the
    // same chain. Every module's summary records its hooks or provider tags, and each loaded
    // module walks the chain once. The workload attests no Vite loader, so no hook question is
    // asked and nothing is reported: the work, not the report. Calls at the modules' top
    // level, no named export of the importers: a compile sees one module, where oxc pairs
    // every named export with every import, and n functions each calling the imports curve
    // already on the base (2.07, 2.14 on 791c09dd6: not this shape's question).
    construct!("imports-context-hook", Siblings, Graph, |n| format!(
        "{}import \"./p.jsx\";{}{FILE}/src/b0.js\nexport * from \"./b1.js\";{FILE}/src/b1.js\nexport * from \"./b2.js\";{FILE}/src/b2.js\nexport * from \"./hook.js\";{FILE}/src/hook.js\nimport {{ createContext, useContext }} from \"solid-js\";\nexport const DialogContext = createContext();\nexport function useDialog() {{\n  const context = useContext(DialogContext);\n  if (context === undefined) throw new Error(\"outside\");\n  return context;\n}}{FILE}/src/p.jsx\nimport {{ DialogContext }} from \"./b0.js\";\nexport const P = (props) => <DialogContext value={{1}}>{{props.children}}</DialogContext>;",
        items(n, "", |i| format!("import \"./c{i}.js\";\n")),
        items(n, "", |i| format!(
            "{FILE}/src/c{i}.js\nimport {{ createEffect as e{i} }} from \"solid-js\";\nimport {{ useDialog as u{i} }} from \"./b0.js\";\nu{i}();\ne{i}(() => {i});"
        ))
    )),
];
