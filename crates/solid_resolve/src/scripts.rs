//! The command lines of a `package.json`'s scripts, read as a shell splits them
//! ([`crate::programs`], ARCHITECTURE.md D12): the paths they pass to `tsc -p`/`-b` (the
//! configs the search reads), and the programs a TypeScript compiler of theirs type-checks
//! (the configs that judge a file for `Ask::Rejected`).
//!
//! A script is split into words and operators: `&&`, `||`, `|`, `&`, `;`, a newline, the
//! parentheses of a subshell and the redirections `<`/`>` end a command, so `tsc -b && echo
//! ok` builds `.` alone, never `echo` and `ok`. A double-quoted word is read without its quotes
//! when nothing in it expands (`"tsconfig app.json"`); a word that may expand or that the
//! platforms' shells read differently (a variable, a substitution, a glob, a brace, a tilde, a
//! backslash, a single quote, which `cmd.exe` keeps) is not plain: it may name any file.
//!
//! **What a script runs.** A command whose program is a TypeScript compiler ([`COMPILERS`],
//! also through `npx`, `pnpm exec`, `node_modules/.bin/…`) type-checks:
//! - with `-p`/`--project X`: the config `X` names (a directory: its `tsconfig.json`);
//! - with `-b`/`--build X Y…`: each of them (none: `.`), and their references (read by the
//!   caller);
//! - with neither: the nearest `tsconfig.json` from the script's directory upward, as `tsc`
//!   finds it.
//!
//! It is unsure ([`Script::runs_unsure`]) when the directory the compiler runs in is not the
//! `package.json`'s (a `cd` before it in the script, a package manager's `--dir`, `-C`,
//! `--prefix`, `--filter`, `--recursive` or `--workspace` before it), a word of the command is
//! not plain (`tsc $FLAGS`), it passes a response file (`@args`) or source files (`tsc a.ts`:
//! a program no config describes). Other scripts are read wherever they call the compiler, so
//! `pnpm run "/^dev:.*/"` or `npm run check` read nothing themselves: the scripts they run are
//! read on their own.

use std::path::Path;

/// The programs that type-check a project as `tsc` does.
pub(crate) const COMPILERS: [&str; 6] = ["tsc", "tsgo", "vue-tsc", "tspc", "ttsc", "tsc-watch"];

/// Flags of a package manager that run the next command in another directory (or several).
const ELSEWHERE: [&str; 13] = [
    "-c",
    "--dir",
    "--prefix",
    "--cwd",
    "-r",
    "--recursive",
    "--filter",
    "-f",
    "--filter-prod",
    "--workspace",
    "--workspaces",
    "-w",
    "-ws",
];

/// A program a script's compiler type-checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Run {
    /// The config a `-p` or `-b` path names (relative to the script's directory; a directory
    /// names its `tsconfig.json`).
    Config(String),
    /// The nearest `tsconfig.json` from the script's directory upward (no `-p`, no `-b`).
    Nearest,
}

/// What [`read`] found in one script.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Script {
    /// The paths passed to `-p`/`--project` (one) or `-b`/`--build` (those that follow, to the
    /// command's end), with any number of dashes, whatever the command, and the response files
    /// (`@args`): the files the search reads.
    pub projects: Vec<String>,
    /// No such path was not plain (a variable, a substitution: it may name any file), and no
    /// response file exists (it may hold any option).
    pub certain: bool,
    /// The programs its compilers type-check.
    pub runs: Vec<Run>,
    /// What a compiler of it type-checks cannot be told (see the module documentation).
    pub runs_unsure: bool,
}

/// A word or an operator of a command line.
#[derive(Debug, PartialEq, Eq)]
enum Token {
    /// What ends a command (`&&`, `||`, `|`, `&`, `;`, a newline, `(`, `)`, `<`, `>`).
    Op,
    /// A word, its quotes removed; `plain` when it names what it says on every platform.
    Word { text: String, plain: bool },
}

/// `script` split into words and operators.
fn tokens(script: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut plain = true;
    let mut started = false;
    let mut chars = script.chars();
    let end = |out: &mut Vec<Token>, text: &mut String, plain: &mut bool, started: &mut bool| {
        if *started {
            out.push(Token::Word {
                text: std::mem::take(text),
                plain: *plain,
            });
        }
        *plain = true;
        *started = false;
    };
    while let Some(c) = chars.next() {
        match c {
            '&' | '|' | ';' | '(' | ')' | '<' | '>' | '\n' | '\r' => {
                // A redirection's descriptor (`2>&1`) is no word of the command.
                if matches!(c, '<' | '>')
                    && started
                    && plain
                    && !text.is_empty()
                    && text.bytes().all(|byte| byte.is_ascii_digit())
                {
                    text.clear();
                    started = false;
                }
                end(&mut out, &mut text, &mut plain, &mut started);
                if out.last() != Some(&Token::Op) {
                    out.push(Token::Op);
                }
            }
            c if c.is_whitespace() => end(&mut out, &mut text, &mut plain, &mut started),
            '"' => {
                started = true;
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == '"' {
                        closed = true;
                        break;
                    }
                    // Expanded inside double quotes, or read differently by `cmd.exe`.
                    if matches!(c, '$' | '`' | '\\' | '%' | '!') {
                        plain = false;
                    }
                    text.push(c);
                }
                plain &= closed;
            }
            '\'' => {
                // `sh` reads it as a quote, `cmd.exe` as a character of the word.
                started = true;
                plain = false;
                text.push(c);
            }
            c => {
                started = true;
                if matches!(
                    c,
                    '$' | '`' | '*' | '?' | '[' | ']' | '{' | '}' | '~' | '%' | '!' | '\\'
                ) {
                    plain = false;
                }
                text.push(c);
            }
        }
    }
    end(&mut out, &mut text, &mut plain, &mut started);
    out
}

/// The commands of `script`: its words between operators.
fn commands(script: &str) -> Vec<Vec<(String, bool)>> {
    let mut commands = vec![Vec::new()];
    for token in tokens(script) {
        match token {
            Token::Op => commands.push(Vec::new()),
            Token::Word { text, plain } => commands
                .last_mut()
                .expect("one command at least")
                .push((text, plain)),
        }
    }
    commands.retain(|command| !command.is_empty());
    commands
}

/// The program a word runs, lower-cased: its last path segment, less a Windows extension.
fn program(word: &str) -> String {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let name = name.to_ascii_lowercase();
    for extension in [".cmd", ".exe", ".ps1"] {
        if let Some(stem) = name.strip_suffix(extension) {
            return stem.to_owned();
        }
    }
    name
}

/// Whether `word` names a TypeScript compiler ([`COMPILERS`]).
pub(crate) fn is_compiler(word: &str) -> bool {
    COMPILERS.contains(&program(word).as_str())
}

/// Whether `lower` (a file's text, lower-cased) may run a TypeScript compiler: some word of it
/// (split at whitespace, quotes, JSON punctuation and shell operators) is one. Read loosely: a
/// doubt, never a proof.
pub(crate) fn names_compiler(lower: &str) -> bool {
    COMPILERS.iter().any(|compiler| lower.contains(compiler))
        && lower
            .split(|c: char| {
                c.is_whitespace()
                    || matches!(
                        c,
                        '"' | '\''
                            | ','
                            | '['
                            | ']'
                            | '{'
                            | '}'
                            | ':'
                            | ';'
                            | '&'
                            | '|'
                            | '('
                            | ')'
                    )
            })
            .any(is_compiler)
}

/// The option a word spells (`--Project=x` → `project`), lower-cased, with what follows its
/// `=`; `None` when it is no option.
fn option(word: &str) -> Option<(String, Option<&str>)> {
    let flag = word.strip_prefix('-')?.trim_start_matches('-');
    if flag.is_empty() {
        return None;
    }
    Some(match flag.split_once('=') {
        Some((name, value)) => (name.to_ascii_lowercase(), Some(value)),
        None => (flag.to_ascii_lowercase(), None),
    })
}

/// Whether `word` is a source file a compiler would check as a root (`tsc a.ts`).
fn is_source_file(word: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"]
        .iter()
        .any(|extension| lower.ends_with(extension))
}

/// Reads `script` (a `package.json` script in `directory`): see [`Script`].
pub(crate) fn read(script: &str, directory: &Path) -> Script {
    let mut found = Script {
        certain: true,
        ..Script::default()
    };
    let mut response = false;
    let mut moved = false;
    for words in commands(script) {
        // The paths passed to `-p`/`-b` and the response files, whatever the command.
        let push = |found: &mut Script, (value, plain): &(String, bool)| {
            if *plain {
                found.projects.push(value.clone());
            } else {
                found.certain = false;
            }
        };
        let mut at = 0;
        while at < words.len() {
            let word = &words[at];
            at += 1;
            if let Some(file) = word.0.strip_prefix('@').filter(|file| !file.is_empty()) {
                // A response file (`tsc @args`); a package name (`--filter @scope/app`) names none.
                response |= directory.join(file).is_file();
                push(&mut found, &(file.to_owned(), word.1));
                continue;
            }
            let Some((flag, value)) = option(&word.0) else {
                continue;
            };
            match (flag.as_str(), value) {
                ("project", Some(value)) => push(&mut found, &(value.to_owned(), word.1)),
                ("p" | "project", None) => {
                    if let Some(value) = words.get(at) {
                        push(&mut found, value);
                        at += 1;
                    }
                }
                ("b" | "build", None) => {
                    while let Some(value) = words.get(at).filter(|value| !value.0.starts_with('-'))
                    {
                        push(&mut found, value);
                        at += 1;
                    }
                }
                _ => {}
            }
        }
        // What a compiler of the command type-checks.
        let first = words
            .iter()
            .find(|(word, _)| !is_assignment(word))
            .map(|(word, _)| program(word));
        if matches!(first.as_deref(), Some("cd" | "pushd" | "popd")) {
            moved = true;
        }
        let Some(compiler) = words.iter().position(|(word, _)| is_compiler(word)) else {
            continue;
        };
        let before = &words[..compiler];
        if moved
            || before.iter().any(|(word, plain)| {
                let lower = word.to_ascii_lowercase();
                let name = lower.split('=').next().unwrap_or(&lower);
                !plain || ELSEWHERE.contains(&name) || name.starts_with("--filter")
            })
        {
            found.runs_unsure = true;
            continue;
        }
        let mut runs = Vec::new();
        let mut at = compiler + 1;
        while at < words.len() {
            let (word, plain) = &words[at];
            at += 1;
            if !plain || word.starts_with('@') {
                found.runs_unsure = true;
                break;
            }
            match option(word) {
                Some((flag, Some(value))) if flag == "project" || flag == "p" => {
                    runs.push(Run::Config(value.to_owned()));
                }
                Some((flag, None)) if flag == "p" || flag == "project" => match words.get(at) {
                    Some((value, true)) => {
                        runs.push(Run::Config(value.clone()));
                        at += 1;
                    }
                    _ => found.runs_unsure = true,
                },
                Some((flag, None)) if flag == "b" || flag == "build" => {
                    let mut any = false;
                    while let Some((value, plain)) =
                        words.get(at).filter(|(value, _)| !value.starts_with('-'))
                    {
                        if !plain {
                            found.runs_unsure = true;
                        }
                        runs.push(Run::Config(value.clone()));
                        any = true;
                        at += 1;
                    }
                    if !any {
                        runs.push(Run::Config(".".to_owned()));
                    }
                }
                Some(_) => {}
                None if is_source_file(word) => found.runs_unsure = true,
                None => {}
            }
        }
        if runs.is_empty() {
            runs.push(Run::Nearest);
        }
        found.runs.extend(runs);
    }
    found.certain &= !response;
    found
}

/// Whether `word` is an environment assignment before a command (`NODE_ENV=production`).
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_here(script: &str) -> Script {
        read(script, Path::new("/nonexistent-solid-scripts"))
    }

    fn config(path: &str) -> Run {
        Run::Config(path.to_owned())
    }

    #[test]
    fn operators_end_a_build() {
        // The minimal trigger of #103: `echo` and `ok` are no projects.
        let found = read_here("tsc -b && echo ok");
        assert_eq!(found.projects, Vec::<String>::new());
        assert!(found.certain);
        assert_eq!(found.runs, [config(".")]);
        assert!(!found.runs_unsure);
        // Without spaces around the operator, and with the other operators.
        for script in [
            "tsc -b&&echo ok",
            "tsc -b || echo ok",
            "tsc -b; echo ok",
            "tsc -b | tee log",
            "tsc -b > log.txt",
            "tsc -b 2>&1",
            "(tsc -b) && echo ok",
        ] {
            let found = read_here(script);
            assert_eq!(found.projects, Vec::<String>::new(), "{script}");
            assert_eq!(found.runs, [config(".")], "{script}");
            assert!(!found.runs_unsure, "{script}");
        }
        // smail's `typecheck`.
        let found = read_here("tsc -b && pnpm --filter smail-worker run typecheck");
        assert_eq!(found.projects, Vec::<String>::new());
        assert_eq!(found.runs, [config(".")]);
        assert!(!found.runs_unsure);
    }

    #[test]
    fn plain_tsc_runs_the_nearest_config() {
        for script in [
            "tsc",
            "tsc --noEmit",
            "tsc --noEmit && echo ok",
            "npx tsc --noEmit",
            "pnpm exec tsc --noEmit",
            "node_modules/.bin/tsc --noEmit",
            "NODE_OPTIONS=--max-old-space-size=4096 tsc --noEmit",
            "vue-tsc --noEmit",
            "tsgo --noEmit --pretty",
        ] {
            let found = read_here(script);
            assert_eq!(found.runs, [Run::Nearest], "{script}");
            assert!(!found.runs_unsure, "{script}");
            assert!(found.projects.is_empty(), "{script}");
        }
    }

    #[test]
    fn projects_and_builds() {
        let found = read_here("npm run x && tsc -p tsconfig.app.json");
        assert_eq!(found.projects, ["tsconfig.app.json"]);
        assert_eq!(found.runs, [config("tsconfig.app.json")]);
        assert!(found.certain && !found.runs_unsure);

        let found = read_here("tsc -b tsconfig.app.json tsconfig.node.json");
        assert_eq!(found.projects, ["tsconfig.app.json", "tsconfig.node.json"]);
        assert_eq!(
            found.runs,
            [config("tsconfig.app.json"), config("tsconfig.node.json")]
        );

        let found = read_here("tsc --build tsconfig.app.json --verbose && vite build");
        assert_eq!(found.projects, ["tsconfig.app.json"]);
        assert_eq!(found.runs, [config("tsconfig.app.json")]);

        let found = read_here("tsc --project=configs/a.json --noEmit");
        assert_eq!(found.projects, ["configs/a.json"]);
        assert_eq!(found.runs, [config("configs/a.json")]);

        // Any number of dashes, any case (TypeScript reads `-project`, `--P`).
        let found = read_here("tsc -PROJECT cfg/ts.cfg");
        assert_eq!(found.runs, [config("cfg/ts.cfg")]);

        // Two compilers in one script.
        let found = read_here("tsc -p a.json && tsc -p b.json");
        assert_eq!(found.runs, [config("a.json"), config("b.json")]);

        // `-p` of another command is read for the search, never as a program run.
        let found = read_here("tsc-alias -p tsconfig.build.json");
        assert_eq!(found.projects, ["tsconfig.build.json"]);
        assert!(found.runs.is_empty());
    }

    #[test]
    fn quoting() {
        // Double quotes around a path that expands nothing: the path.
        let found = read_here(r#"tsc -p "tsconfig app.json""#);
        assert_eq!(found.projects, ["tsconfig app.json"]);
        assert!(found.certain);
        assert_eq!(found.runs, [config("tsconfig app.json")]);
        // smail's `dev`: no compiler, no project, nothing unsure.
        let found = read_here(r#"pnpm run "/^dev:.*/""#);
        assert_eq!(
            found,
            Script {
                certain: true,
                ..Script::default()
            }
        );
        // A quoted operator is a word.
        let found = read_here(r#"echo "a && tsc -p x.json""#);
        assert!(found.runs.is_empty());
        // What may expand, or reads differently on Windows: not plain.
        for script in [
            "tsc -p $TSCONFIG",
            r#"tsc -p "$DIR/tsconfig.json""#,
            "tsc -p 'tsconfig.app.json'",
            r"tsc -p cfg/ts\ cfg",
            "tsc --project=`pwd`/x",
            "tsc -p configs/*.json",
            r#"tsc -p "unterminated"#,
        ] {
            let found = read_here(script);
            assert!(!found.certain, "{script}");
            assert!(found.runs_unsure, "{script}");
        }
    }

    #[test]
    fn unsure_runs() {
        for script in [
            "cd packages/app && tsc --noEmit",
            "pnpm --dir packages/app exec tsc --noEmit",
            "pnpm -C packages/app exec tsc",
            "pnpm -r exec tsc --noEmit",
            "pnpm --filter=@scope/app exec tsc",
            "npm --prefix app exec tsc",
            "yarn --cwd app tsc",
            "npm exec --workspaces tsc",
            "tsc $FLAGS",
            "tsc @args.txt",
            "tsc --noEmit src/index.ts",
        ] {
            assert!(read_here(script).runs_unsure, "{script}");
        }
        // A package manager's filter that runs a script, not a compiler: nothing.
        let found = read_here("pnpm --filter=@codeimage/* --recursive --parallel typecheck");
        assert!(!found.runs_unsure);
        assert!(found.runs.is_empty());
    }

    #[test]
    fn compiler_names() {
        assert!(names_compiler(
            r#"{ "scripts": { "tc": "tsc -b && echo ok" } }"#
        ));
        assert!(names_compiler(r#"{ "executor": "@nx/js:tsc" }"#));
        assert!(names_compiler(r#""command": "npx vue-tsc --noemit""#));
        assert!(!names_compiler(
            r#"{ "tsbuildinfofile": "./node_modules/.tmp/tsconfig.app.tsbuildinfo" }"#
        ));
        assert!(!names_compiler(
            r#"{ "scripts": { "build": "vite build" } }"#
        ));
    }
}
