use oxc_allocator::Allocator;
use solid_kernel::Document;

fn is_script(name: &str, source: &str) -> bool {
    let allocator = Allocator::default();
    let document = Document::new(source, name);
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    solid_semantic::script::is_script(&module.program)
}

#[test]
fn module_syntax() {
    for script in [
        "var a = 1;",
        "let b; function f() { import('x'); }",
        "const c = 1; { let d; }",
    ] {
        assert!(is_script("a.jsx", script), "{script}");
    }
    for module in [
        "import 'x';",
        "import a from 'x';",
        "export {};",
        "export const a = 1;",
        "export default 1;",
        "export * from 'x';",
        "export { a } from 'x';",
        "const a = 1; export { a };",
    ] {
        assert!(!is_script("a.jsx", module), "{module}");
    }
    for module in [
        "import a = require('x');",
        "export = 1;",
        "import type { A } from 'x';",
    ] {
        assert!(!is_script("a.ts", module), "{module}");
    }
}
