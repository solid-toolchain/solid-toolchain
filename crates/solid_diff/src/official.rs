//! Another build of the compiler's exports, through Node: the official `@solidjs/compiler` from
//! npm (`ARCHITECTURE.md` §3.2). [`Official`] implements [`Binding`], so every task runs on it
//! exactly as on this compiler, and `solid-diff --official <dir>` compares the two.
//!
//! Each worker is a Node process running `official-worker.cjs`, which loads the package's napi
//! binding (its platform package, or the WASI one) from `<dir>/node_modules` and calls its
//! exports directly, as [`crate::tasks::Native`] calls this compiler's: the package's JS
//! wrapper (option validation) is bypassed on both sides.
//!
//! The protocol: one JSON request per line on stdin, `{"fn", "code", "options"}`; each reply is
//! a fixed number of optional strings, each `<byte length>\n<bytes>` or `-1\n` for none.

use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;

use napi::Either;
use solidjs_compiler::{
    DirectiveImportOption, RefreshPassOption, RendererOption, ServerFunctionMeta,
    SourceNamesOption, SourceNamesPassOption, TransformDirectivesOptions,
    TransformDirectivesResult, TransformLazyOptions, TransformOptions, TransformPassesOption,
    TransformRefreshOptions, TransformResult, TransformSourceNamesOptions,
};

use crate::Outcome;
use crate::tasks::Binding;

/// The official compiler, through a pool of Node workers.
pub struct Official {
    idle: Mutex<Vec<Worker>>,
    package_dir: String,
    version: String,
}

struct Worker {
    // Kept so the process is reaped with the pool.
    _child: Child,
    stdin: BufWriter<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl Official {
    /// Workers load `@solidjs/compiler` installed under `package_dir` (a directory with
    /// `node_modules/@solidjs/compiler`).
    pub fn new(package_dir: &Path) -> Self {
        let package_dir = package_dir
            .canonicalize()
            .expect("the official compiler's directory")
            .display()
            .to_string();
        let manifest = std::fs::read_to_string(
            Path::new(&package_dir).join("node_modules/@solidjs/compiler/package.json"),
        )
        .expect("@solidjs/compiler installed under the directory");
        let version = manifest
            .split("\"version\"")
            .nth(1)
            .and_then(|rest| rest.split('"').nth(1))
            .unwrap_or("?")
            .to_owned();
        Official {
            idle: Mutex::new(Vec::new()),
            package_dir,
            version,
        }
    }

    /// The installed `@solidjs/compiler` version.
    pub fn version(&self) -> &str {
        &self.version
    }

    fn spawn(&self) -> Worker {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("official-worker.cjs");
        let mut child = Command::new("node")
            .arg(script)
            .arg(&self.package_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("start node");
        Worker {
            stdin: BufWriter::new(child.stdin.take().expect("stdin")),
            stdout: BufReader::new(child.stdout.take().expect("stdout")),
            _child: child,
        }
    }

    /// Sends one request and reads `fields` optional strings back.
    fn call(
        &self,
        function: &str,
        code: &str,
        options: String,
        fields: usize,
    ) -> Vec<Option<String>> {
        let worker = self.idle.lock().expect("the worker pool").pop();
        let mut worker = worker.unwrap_or_else(|| self.spawn());
        let mut request = String::with_capacity(code.len() + options.len() + 32);
        request.push_str("{\"fn\":");
        string(&mut request, function);
        request.push_str(",\"code\":");
        string(&mut request, code);
        request.push_str(",\"options\":");
        request.push_str(&options);
        request.push_str("}\n");
        worker
            .stdin
            .write_all(request.as_bytes())
            .and_then(|()| worker.stdin.flush())
            .expect("write to the worker");
        let reply = (0..fields)
            .map(|_| read_field(&mut worker.stdout))
            .collect();
        self.idle.lock().expect("the worker pool").push(worker);
        reply
    }

    fn result(&self, function: &str, code: &str, options: String) -> napi::Result<TransformResult> {
        let mut reply = self.call(function, code, options, 5).into_iter();
        let mut next = || reply.next().flatten();
        if let Some(error) = next() {
            return Err(napi::Error::from_reason(error));
        }
        Ok(TransformResult {
            code: next().unwrap_or_default(),
            map: next(),
            css: next(),
            css_hash: next(),
            diagnostics: None,
            error: None,
            identity_read: None,
        })
    }
}

fn read_field(stdout: &mut BufReader<ChildStdout>) -> Option<String> {
    let mut line = String::new();
    stdout.read_line(&mut line).expect("read from the worker");
    let length: i64 = line
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("the official worker stopped (read {line:?})"));
    if length < 0 {
        return None;
    }
    let mut bytes = vec![0; length as usize];
    stdout.read_exact(&mut bytes).expect("read from the worker");
    Some(String::from_utf8(bytes).expect("UTF-8 from the worker"))
}

impl Binding for Official {
    fn transform(&self, code: String, options: TransformOptions) -> napi::Result<TransformResult> {
        self.result("transform", &code, transform_options(&options))
    }

    fn transform_lazy(
        &self,
        code: String,
        options: TransformLazyOptions,
    ) -> napi::Result<TransformResult> {
        let TransformLazyOptions {
            filename,
            source_map,
        } = &options;
        let mut o = Object::default();
        o.string("filename", filename);
        o.bool("sourceMap", source_map);
        self.result("transformLazy", &code, o.end())
    }

    fn transform_refresh(
        &self,
        code: String,
        options: TransformRefreshOptions,
    ) -> napi::Result<TransformResult> {
        let TransformRefreshOptions {
            filename,
            root,
            bundler,
            fix_render,
            granular,
            jsx,
            import_source,
            source_map,
        } = &options;
        let mut o = Object::default();
        o.string("filename", filename);
        o.string("root", root);
        o.string("bundler", bundler);
        o.bool("fixRender", fix_render);
        o.bool("granular", granular);
        o.bool("jsx", jsx);
        o.string("importSource", import_source);
        o.bool("sourceMap", source_map);
        self.result("transformRefresh", &code, o.end())
    }

    fn transform_directives(
        &self,
        code: String,
        options: TransformDirectivesOptions,
    ) -> napi::Result<TransformDirectivesResult> {
        let TransformDirectivesOptions {
            filename,
            root,
            mode,
            env,
            directive,
            source_map,
            register,
            create,
        } = &options;
        let mut o = Object::default();
        o.string("filename", filename);
        o.string("root", root);
        o.string("mode", mode);
        o.string("env", env);
        o.string("directive", directive);
        o.bool("sourceMap", source_map);
        o.raw("register", register.as_ref().map(directive_import));
        o.raw("create", create.as_ref().map(directive_import));
        let mut reply = self
            .call("transformDirectives", &code, o.end(), 5)
            .into_iter();
        let mut next = || reply.next().flatten();
        if let Some(error) = next() {
            return Err(napi::Error::from_reason(error));
        }
        let code = next().unwrap_or_default();
        let map = next();
        let valid = next().as_deref() == Some("true");
        // One function per line: id, name and the comma-joined exports, tab-separated.
        let functions = next()
            .unwrap_or_default()
            .lines()
            .map(|line| {
                let mut parts = line.split('\t');
                let mut part = || parts.next().unwrap_or_default().to_owned();
                let (id, name, exports) = (part(), part(), part());
                ServerFunctionMeta {
                    id,
                    name,
                    exports: exports
                        .split(',')
                        .filter(|export| !export.is_empty())
                        .map(str::to_owned)
                        .collect(),
                }
            })
            .collect();
        Ok(TransformDirectivesResult {
            code,
            map,
            valid,
            functions,
        })
    }

    fn transform_source_names(
        &self,
        code: String,
        options: TransformSourceNamesOptions,
    ) -> napi::Result<TransformResult> {
        let TransformSourceNamesOptions {
            filename,
            locations,
            root,
            source_map,
        } = &options;
        let mut o = Object::default();
        o.string("filename", filename);
        o.bool("locations", locations);
        o.string("root", root);
        o.bool("sourceMap", source_map);
        self.result("transformSourceNames", &code, o.end())
    }

    /// Code, map and CSS only: the mappings and embedded regions are this crate's `Debug`
    /// format on the native side, so `meta` is left out of the comparison.
    fn project_tsrx(&self, code: &str, filename: Option<String>) -> Outcome {
        let mut o = Object::default();
        o.string("filename", &filename);
        let mut reply = self
            .call("projectTsrxForTypecheck", code, o.end(), 5)
            .into_iter();
        let mut next = || reply.next().flatten();
        if let Some(error) = next() {
            return Outcome {
                error: Some(error),
                ..Outcome::default()
            };
        }
        Outcome {
            code: next().unwrap_or_default(),
            map: next(),
            css: next(),
            css_hash: next(),
            ..Outcome::default()
        }
    }
}

/// `transform`'s options as JavaScript passes them. Every field is named (no `..`), so a new
/// option fails to compile here until it is sent.
fn transform_options(options: &TransformOptions) -> String {
    let TransformOptions {
        filename,
        root,
        syntax,
        module_name,
        generate,
        hydratable,
        dev,
        source_names,
        source_map,
        context_to_custom_elements,
        delegate_events,
        delegated_events,
        omit_quotes,
        omit_attribute_spacing,
        inline_styles,
        effect_wrapper,
        wrap_conditionals,
        lower_show,
        memo_wrapper,
        static_marker,
        require_import_source,
        validate,
        omit_nested_closing_tags,
        omit_last_closing_tag,
        hoist_props,
        built_ins,
        renderers,
        passes,
        // This compiler's lint rules and what they read: the official compiler has none, and
        // they never change the output.
        checks: _,
        server_directive: _,
        check_js: _,
        render: _,
        project_root: _,
    } = options;
    let mut o = Object::default();
    o.string("filename", filename);
    o.string("root", root);
    o.string("syntax", syntax);
    o.string("moduleName", module_name);
    o.string("generate", generate);
    o.bool("hydratable", hydratable);
    o.bool("dev", dev);
    o.raw(
        "sourceNames",
        source_names.as_ref().map(|value| match value {
            Either::A(enabled) => enabled.to_string(),
            Either::B(SourceNamesOption {
                components,
                bindings,
                locations,
            }) => {
                let mut n = Object::default();
                n.bool("components", components);
                n.bool("bindings", bindings);
                n.bool("locations", locations);
                n.end()
            }
        }),
    );
    o.bool("sourceMap", source_map);
    o.bool("contextToCustomElements", context_to_custom_elements);
    o.bool("delegateEvents", delegate_events);
    o.strings("delegatedEvents", delegated_events);
    o.bool("omitQuotes", omit_quotes);
    o.bool("omitAttributeSpacing", omit_attribute_spacing);
    o.bool("inlineStyles", inline_styles);
    o.either("effectWrapper", effect_wrapper);
    o.bool("wrapConditionals", wrap_conditionals);
    o.bool("lowerShow", lower_show);
    o.either("memoWrapper", memo_wrapper);
    o.string("staticMarker", static_marker);
    o.string("requireImportSource", require_import_source);
    o.bool("validate", validate);
    o.bool("omitNestedClosingTags", omit_nested_closing_tags);
    o.bool("omitLastClosingTag", omit_last_closing_tag);
    o.bool("hoistProps", hoist_props);
    o.strings("builtIns", built_ins);
    o.raw(
        "renderers",
        renderers.as_ref().map(|renderers| {
            let items: Vec<String> = renderers
                .iter()
                .map(
                    |RendererOption {
                         name,
                         module_name,
                         elements,
                     }| {
                        let mut r = Object::default();
                        r.string("name", &Some(name.clone()));
                        r.string("moduleName", module_name);
                        r.strings("elements", &Some(elements.clone()));
                        r.end()
                    },
                )
                .collect();
            format!("[{}]", items.join(","))
        }),
    );
    o.raw(
        "passes",
        passes.as_ref().map(
            |TransformPassesOption {
                 source_names,
                 lazy,
                 refresh,
             }| {
                let mut p = Object::default();
                p.raw(
                    "sourceNames",
                    source_names
                        .as_ref()
                        .map(|SourceNamesPassOption { locations }| {
                            let mut n = Object::default();
                            n.bool("locations", locations);
                            n.end()
                        }),
                );
                p.bool("lazy", lazy);
                p.raw(
                    "refresh",
                    refresh.as_ref().map(
                        |RefreshPassOption {
                             bundler,
                             fix_render,
                             granular,
                             import_source,
                         }| {
                            let mut r = Object::default();
                            r.string("bundler", bundler);
                            r.bool("fixRender", fix_render);
                            r.bool("granular", granular);
                            r.string("importSource", import_source);
                            r.end()
                        },
                    ),
                );
                p.end()
            },
        ),
    );
    o.end()
}

fn directive_import(option: &DirectiveImportOption) -> String {
    let DirectiveImportOption { kind, name, source } = option;
    let mut o = Object::default();
    o.string("kind", kind);
    o.string("name", name);
    o.string("source", &Some(source.clone()));
    o.end()
}

/// A JSON object; `None` fields are left out, as JavaScript leaves out an option.
#[derive(Default)]
struct Object(String);

impl Object {
    fn raw(&mut self, key: &str, value: Option<String>) {
        let Some(value) = value else { return };
        self.0.push(if self.0.is_empty() { '{' } else { ',' });
        string(&mut self.0, key);
        self.0.push(':');
        self.0.push_str(&value);
    }
    fn string(&mut self, key: &str, value: &Option<String>) {
        self.raw(
            key,
            value.as_deref().map(|value| {
                let mut out = String::new();
                string(&mut out, value);
                out
            }),
        );
    }
    fn bool(&mut self, key: &str, value: &Option<bool>) {
        self.raw(key, value.map(|value| value.to_string()));
    }
    fn strings(&mut self, key: &str, value: &Option<Vec<String>>) {
        self.raw(
            key,
            value.as_ref().map(|values| {
                let mut out = String::from("[");
                for (i, value) in values.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    string(&mut out, value);
                }
                out.push(']');
                out
            }),
        );
    }
    fn either(&mut self, key: &str, value: &Option<Either<bool, String>>) {
        self.raw(
            key,
            value.as_ref().map(|value| match value {
                Either::A(flag) => flag.to_string(),
                Either::B(name) => {
                    let mut out = String::new();
                    string(&mut out, name);
                    out
                }
            }),
        );
    }
    fn end(mut self) -> String {
        if self.0.is_empty() {
            return "{}".to_owned();
        }
        self.0.push('}');
        self.0
    }
}

/// `value` as a JSON string.
fn string(out: &mut String, value: &str) {
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
