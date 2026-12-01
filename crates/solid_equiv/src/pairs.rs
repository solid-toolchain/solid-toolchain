//! Hand-written variant pairs (`crates/solid_equiv/pairs/<case>/`): the harness's own test
//! inputs. Each case has `a.<ext>` and `b.<ext>` (each side compiles its own source; normally
//! both sides are this compiler), optionally `a.server.<ext>` / `b.server.<ext>` (the source that
//! side's SSR modes compile instead, to model a client/server divergence), and `expect.tsv`: the
//! `scenario<TAB>category` differences the harness must find, exactly (none: the pair must come
//! out equal). Other files in the directory are importable helpers.

use std::path::{Path, PathBuf};

use solid_diff::{Input, InputKind};

use crate::graph::CaseInput;

pub struct Pair {
    pub case: CaseInput,
    /// The differences expected, sorted.
    pub expected: Vec<(String, String)>,
}

pub fn pairs_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("pairs")
}

fn find(dir: &Path, stem: &str) -> Option<Input> {
    for extension in ["tsx", "jsx", "tsrx"] {
        let path = dir.join(format!("{stem}.{extension}"));
        if let Ok(source) = std::fs::read_to_string(&path) {
            let filename = format!("{}.{extension}", dir.file_name()?.to_string_lossy());
            return Some(Input {
                kind: InputKind::of(&filename),
                filename,
                path,
                source,
            });
        }
    }
    None
}

pub fn discover() -> Vec<Pair> {
    let Ok(entries) = std::fs::read_dir(pairs_dir()) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs.into_iter()
        .filter_map(|dir| {
            let a = find(&dir, "a")?;
            let b = find(&dir, "b")?;
            let a_server = find(&dir, "a.server");
            let b_server = find(&dir, "b.server");
            let expect = std::fs::read_to_string(dir.join("expect.tsv")).unwrap_or_default();
            let mut expected: Vec<(String, String)> = expect
                .lines()
                .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
                .map(|line| {
                    let (scenario, category) = line.split_once('\t').unwrap_or((line, ""));
                    (scenario.trim().to_owned(), category.trim().to_owned())
                })
                .collect();
            expected.sort();
            let name = dir.file_name()?.to_string_lossy().into_owned();
            Some(Pair {
                case: CaseInput {
                    key: format!("pairs/{name}"),
                    entry: a.clone(),
                    variants: Some([[Some(a), a_server], [Some(b), b_server]]),
                },
                expected,
            })
        })
        .collect()
}
