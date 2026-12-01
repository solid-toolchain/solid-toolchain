//! Workspace packages' manifests read with their build outputs mapped back to their sources.
//!
//! A monorepo's package usually publishes `exports: { ".": "./dist/index.js" }` (or `main`,
//! `module`) and is consumed by its siblings through a `node_modules` symlink. Resolving that
//! literally needs a build first and lands on compiled output (no JSX, no `createSignal` calls a
//! summary can read). What TypeScript's project references and bundlers' `source` conventions
//! do instead is what this does: a target under the package's output directory is replaced by
//! the source file that exists at the same place under its source root.
//!
//! For each target string of `exports` (every condition, every subpath, patterns included),
//! `imports`, `module` and `main`:
//!
//! 1. the main entry (`"."`, the `exports` sugar, `module`, `main`) is the `source` field's
//!    file when the manifest has one and it exists (Parcel's and microbundle's convention);
//! 2. otherwise, a target under an output directory (the package's `tsconfig.json`
//!    `compilerOptions.outDir` or `declarationDir`, then `dist`, `build`, `lib`, `out`), with
//!    one format directory after it optionally dropped (`esm`, `cjs`, `es`, `mjs`, `types`,
//!    ...), is looked up under a source root (`rootDir`, then `src`, then the package
//!    directory): the first existing file with the target's stem and a source extension
//!    (`.tsx`, `.ts`, `.jsx`, `.js`, `.mts`, `.cts`) replaces it. A `.d.ts` target maps the same
//!    way. A pattern (`./dist/*.js`) maps to the first source root that exists as a directory,
//!    keeping its extension (the resolver's `.js` → `.ts` mapping finds the file).
//!
//! A target with no source counterpart is left as it is.

use std::path::Path;

use serde_json::Value;

/// Output directories tried when the package's `tsconfig.json` names none (or after it).
const OUTPUT_DIRS: [&str; 4] = ["dist", "build", "lib", "out"];
/// A format directory a build puts under its output directory.
const FORMAT_DIRS: [&str; 11] = [
    "esm", "cjs", "es", "mjs", "types", "module", "modules", "commonjs", "browser", "node", "umd",
];
const SOURCE_EXTENSIONS: [&str; 6] = [".tsx", ".ts", ".jsx", ".js", ".mts", ".cts"];
const OUTPUT_EXTENSIONS: [&str; 9] = [
    ".d.ts", ".d.mts", ".d.cts", ".js", ".mjs", ".cjs", ".jsx", ".ts", ".tsx",
];

/// The manifest at `path` (a workspace package's `package.json`, real path) with build outputs
/// mapped to sources; `None` when nothing maps (or it does not parse).
pub fn rewrite_manifest(path: &Path, bytes: &[u8]) -> Option<String> {
    let directory = path.parent()?;
    let mut manifest: Value = serde_json::from_slice(bytes).ok()?;
    let layout = Layout::read(directory, &manifest);
    let object = manifest.as_object_mut()?;
    let mut changed = false;
    if let Some(exports) = object.get_mut("exports") {
        let sugar = match exports {
            Value::Object(map) => !map.keys().any(|key| key.starts_with('.')),
            _ => true,
        };
        if sugar {
            changed |= layout.map_value(exports, true);
        } else if let Value::Object(map) = exports {
            for (subpath, target) in map.iter_mut() {
                changed |= layout.map_value(target, subpath == ".");
            }
        }
    }
    if let Some(Value::Object(imports)) = object.get_mut("imports") {
        for target in imports.values_mut() {
            changed |= layout.map_value(target, false);
        }
    }
    for field in ["module", "main"] {
        if let Some(target) = object.get_mut(field) {
            changed |= layout.map_value(target, true);
        }
    }
    changed.then(|| manifest.to_string())
}

struct Layout<'a> {
    directory: &'a Path,
    /// The `source` field, when its file exists (relative, without `./`).
    source: Option<String>,
    outputs: Vec<String>,
    roots: Vec<String>,
}

impl<'a> Layout<'a> {
    fn read(directory: &'a Path, manifest: &Value) -> Layout<'a> {
        let source = manifest
            .get("source")
            .and_then(Value::as_str)
            .map(clean)
            .filter(|source| directory.join(source).is_file());
        let options = std::fs::read_to_string(directory.join("tsconfig.json"))
            .ok()
            .and_then(|mut text| {
                json_strip_comments::strip(&mut text).ok()?;
                let value: Value = serde_json::from_str(&text).ok()?;
                value.get("compilerOptions").cloned()
            });
        let option = |name: &str| {
            options
                .as_ref()
                .and_then(|options| options.get(name))
                .and_then(Value::as_str)
                .map(clean)
        };
        let mut outputs: Vec<String> = Vec::new();
        for output in [option("outDir"), option("declarationDir")]
            .into_iter()
            .flatten()
            .chain(OUTPUT_DIRS.map(String::from))
        {
            if !output.is_empty() && !outputs.contains(&output) {
                outputs.push(output);
            }
        }
        let mut roots: Vec<String> = Vec::new();
        for root in option("rootDir")
            .into_iter()
            .chain(["src".to_owned(), String::new()])
        {
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
        Layout {
            directory,
            source,
            outputs,
            roots,
        }
    }

    /// Maps every target string in `value` (a string, a conditions object, an array).
    fn map_value(&self, value: &mut Value, main: bool) -> bool {
        match value {
            Value::String(target) => match self.map_target(target, main) {
                Some(mapped) => {
                    *target = mapped;
                    true
                }
                None => false,
            },
            Value::Array(items) => items
                .iter_mut()
                .fold(false, |changed, item| self.map_value(item, main) | changed),
            Value::Object(conditions) => conditions
                .values_mut()
                .fold(false, |changed, item| self.map_value(item, main) | changed),
            _ => false,
        }
    }

    fn map_target(&self, target: &str, main: bool) -> Option<String> {
        let relative = clean(target);
        if main && let Some(source) = &self.source {
            return (relative != *source).then(|| format!("./{source}"));
        }
        let rest = self.outputs.iter().find_map(|output| {
            relative
                .strip_prefix(output.as_str())
                .and_then(|rest| rest.strip_prefix('/'))
        })?;
        let mut rests = vec![rest.to_owned()];
        if let Some((first, after)) = rest.split_once('/')
            && FORMAT_DIRS.contains(&first)
        {
            rests.push(after.to_owned());
        }
        for root in &self.roots {
            for rest in &rests {
                let candidate = if root.is_empty() {
                    rest.clone()
                } else {
                    format!("{root}/{rest}")
                };
                if candidate.contains('*') {
                    let fixed = candidate.split('*').next().unwrap_or("");
                    let fixed_dir = fixed.rsplit_once('/').map_or("", |(dir, _)| dir);
                    if !root.is_empty() && self.directory.join(fixed_dir).is_dir() {
                        let mut mapped = candidate.clone();
                        for (declaration, js) in
                            [(".d.ts", ".js"), (".d.mts", ".mjs"), (".d.cts", ".cjs")]
                        {
                            if let Some(stem) = mapped.strip_suffix(declaration) {
                                mapped = format!("{stem}{js}");
                                break;
                            }
                        }
                        return Some(format!("./{mapped}"));
                    }
                    continue;
                }
                let stem = OUTPUT_EXTENSIONS
                    .iter()
                    .find_map(|extension| candidate.strip_suffix(extension))
                    .unwrap_or(&candidate);
                for extension in SOURCE_EXTENSIONS {
                    let file = format!("{stem}{extension}");
                    if self.directory.join(&file).is_file() {
                        return Some(format!("./{file}"));
                    }
                }
            }
        }
        None
    }
}

/// `./a/b` and `a/b` as `a/b`; `.` as the empty string.
fn clean(path: &str) -> String {
    let path = path.trim_start_matches("./");
    if path == "." {
        String::new()
    } else {
        path.trim_end_matches('/').to_owned()
    }
}
