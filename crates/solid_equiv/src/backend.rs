//! The two sides: which compiler (this one, the official one through Node, or outputs saved by
//! an earlier run) with which option overrides, and the four modes every input is compiled in.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use napi::Either;
use solid_diff::Official;
use solid_diff::tasks::{Binding, Native};
use solidjs_compiler::TransformOptions;

/// The compile modes a module case runs: the client render, SSR, and the hydratable pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Dom,
    DomHydratable,
    Ssr,
    SsrHydratable,
}

impl Mode {
    pub const ALL: [Mode; 4] = [
        Mode::Dom,
        Mode::DomHydratable,
        Mode::Ssr,
        Mode::SsrHydratable,
    ];

    /// The runner's name for the mode.
    pub fn key(self) -> &'static str {
        match self {
            Mode::Dom => "dom",
            Mode::DomHydratable => "domH",
            Mode::Ssr => "ssr",
            Mode::SsrHydratable => "ssrH",
        }
    }

    /// The `solid-diff` task with the same options (`jsx/<mode>`).
    pub fn task(self) -> &'static str {
        match self {
            Mode::Dom => "jsx/dom",
            Mode::DomHydratable => "jsx/dom-hydratable",
            Mode::Ssr => "jsx/ssr",
            Mode::SsrHydratable => "jsx/ssr-hydratable",
        }
    }

    pub fn server(self) -> bool {
        matches!(self, Mode::Ssr | Mode::SsrHydratable)
    }

    fn adjust(self, options: &mut TransformOptions) {
        match self {
            Mode::Dom => {}
            Mode::DomHydratable => options.hydratable = Some(true),
            Mode::Ssr => options.generate = Some("ssr".into()),
            Mode::SsrHydratable => {
                options.generate = Some("ssr".into());
                options.hydratable = Some(true);
            }
        }
    }
}

enum Compiler {
    Ours,
    Official(Arc<Official>),
    Saved(PathBuf),
}

/// One side: a compiler and the options it overrides.
pub struct Backend {
    compiler: Compiler,
    overrides: Vec<(String, String)>,
    pub label: String,
}

impl Backend {
    /// `ours`, `official:<dir>` (a directory with `node_modules/@solidjs/compiler`) or
    /// `saved:<dir>` (a `--save` directory), each optionally followed by `+<option>=<value>`
    /// overrides (`ours+lowerShow=false`).
    pub fn parse(spec: &str) -> Result<Backend, String> {
        let mut parts = spec.split('+');
        let head = parts.next().unwrap_or_default();
        let mut overrides = Vec::new();
        for part in parts {
            let (key, value) = part
                .split_once('=')
                .ok_or_else(|| format!("an override is <option>=<value>: {part:?}"))?;
            apply_override(&mut TransformOptions::default(), key, value)?;
            overrides.push((key.to_owned(), value.to_owned()));
        }
        let compiler = if head == "ours" {
            Compiler::Ours
        } else if let Some(dir) = head.strip_prefix("official:") {
            let dir = Path::new(dir);
            if !dir
                .join("node_modules/@solidjs/compiler/package.json")
                .exists()
            {
                return Err(format!(
                    "{}: no node_modules/@solidjs/compiler (npm install @solidjs/compiler there)",
                    dir.display()
                ));
            }
            Compiler::Official(Arc::new(Official::new(dir)))
        } else if let Some(dir) = head.strip_prefix("saved:") {
            Compiler::Saved(PathBuf::from(dir))
        } else {
            return Err(format!(
                "a side is ours, official:<dir> or saved:<dir>, with +<option>=<value> overrides: {spec:?}"
            ));
        };
        let label = match &compiler {
            Compiler::Official(official) => {
                format!("official {}{}", official.version(), &spec[head.len()..])
            }
            _ => spec.to_owned(),
        };
        Ok(Backend {
            compiler,
            overrides,
            label,
        })
    }

    /// The official compiler, when this side is it.
    pub fn official(&self) -> Option<&Official> {
        match &self.compiler {
            Compiler::Official(official) => Some(official),
            _ => None,
        }
    }

    /// This compiler with its default options.
    pub fn is_plain_ours(&self) -> bool {
        matches!(self.compiler, Compiler::Ours) && self.overrides.is_empty()
    }

    /// `source` (named `filename`, stored under `key`) compiled in `mode`: the code, or the
    /// compile error.
    pub fn compile(
        &self,
        key: &str,
        filename: &str,
        source: &str,
        mode: Mode,
    ) -> Result<String, String> {
        let binding: &dyn Binding = match &self.compiler {
            Compiler::Ours => &Native,
            Compiler::Official(official) => official.as_ref(),
            Compiler::Saved(dir) => return load_saved(dir, key, mode),
        };
        let mut options = TransformOptions {
            filename: Some(filename.to_owned()),
            ..Default::default()
        };
        mode.adjust(&mut options);
        for (key, value) in &self.overrides {
            apply_override(&mut options, key, value).expect("checked when parsed");
        }
        binding
            .transform(source.to_owned(), options)
            .map(|result| result.code)
            .map_err(|error| error.reason.clone())
    }
}

/// Where `--save` keeps one output: the key with `/` as `__`, then the mode.
pub fn saved_path(dir: &Path, key: &str, mode: Mode) -> PathBuf {
    dir.join(format!("{}.{}", key.replace('/', "__"), mode.key()))
}

pub fn save(dir: &Path, key: &str, mode: Mode, output: &Result<String, String>) {
    let path = saved_path(dir, key, mode);
    let (path, text) = match output {
        Ok(code) => (path.with_extension(format!("{}.js", mode.key())), code),
        Err(error) => (path.with_extension(format!("{}.err", mode.key())), error),
    };
    std::fs::write(&path, text).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
}

fn load_saved(dir: &Path, key: &str, mode: Mode) -> Result<String, String> {
    let base = saved_path(dir, key, mode);
    if let Ok(code) = std::fs::read_to_string(base.with_extension(format!("{}.js", mode.key()))) {
        return Ok(code);
    }
    if let Ok(error) = std::fs::read_to_string(base.with_extension(format!("{}.err", mode.key()))) {
        return Err(error);
    }
    Err(format!(
        "not saved in {}: {key} ({})",
        dir.display(),
        mode.key()
    ))
}

fn apply_override(options: &mut TransformOptions, key: &str, value: &str) -> Result<(), String> {
    let flag = || match value {
        "true" => Ok(Some(true)),
        "false" => Ok(Some(false)),
        _ => Err(format!("{key} takes true or false, not {value:?}")),
    };
    match key {
        "lowerShow" => options.lower_show = flag()?,
        "wrapConditionals" => options.wrap_conditionals = flag()?,
        "inlineStyles" => options.inline_styles = flag()?,
        "delegateEvents" => options.delegate_events = flag()?,
        "hoistProps" => options.hoist_props = flag()?,
        "omitNestedClosingTags" => options.omit_nested_closing_tags = flag()?,
        "omitLastClosingTag" => options.omit_last_closing_tag = flag()?,
        "omitQuotes" => options.omit_quotes = flag()?,
        "omitAttributeSpacing" => options.omit_attribute_spacing = flag()?,
        "contextToCustomElements" => options.context_to_custom_elements = flag()?,
        "validate" => options.validate = flag()?,
        "dev" => options.dev = flag()?,
        "moduleName" => options.module_name = Some(value.to_owned()),
        "staticMarker" => options.static_marker = Some(value.to_owned()),
        "effectWrapper" => options.effect_wrapper = Some(Either::B(value.to_owned())),
        "memoWrapper" => options.memo_wrapper = Some(Either::B(value.to_owned())),
        "builtIns" => {
            options.built_ins = Some(value.split(',').map(str::to_owned).collect());
        }
        // What `@solidjs/vite-plugin` 3.0.1's development server runs before the JSX
        // transform of every module outside `node_modules` (`needRefresh`): the `lazy()` pass,
        // then the refresh pass with `bundler: "vite"`, `fixRender: true` and
        // `importSource: "solid-js/refresh"` (`refresh=vite`).
        "refresh" => {
            if value != "vite" {
                return Err(format!("refresh takes vite, not {value:?}"));
            }
            options.passes = Some(solidjs_compiler::TransformPassesOption {
                lazy: Some(true),
                refresh: Some(solidjs_compiler::RefreshPassOption {
                    bundler: Some("vite".to_owned()),
                    fix_render: Some(true),
                    import_source: Some("solid-js/refresh".to_owned()),
                    ..Default::default()
                }),
                ..Default::default()
            });
        }
        _ => return Err(format!("unknown or unsupported option override {key:?}")),
    }
    Ok(())
}
