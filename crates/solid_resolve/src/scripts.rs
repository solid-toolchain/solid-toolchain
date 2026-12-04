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
//! - with `-b`/`--build`: every plain word of the command that is no option, wherever it sits
//!   (`tsc -b --verbose a.json` builds `a.json`; none: `.`), and their references (read by the
//!   caller);
//! - with neither: the nearest `tsconfig.json` from the script's directory upward, as `tsc`
//!   finds it.
//!
//! A double-quoted command line run as it is (`sh -c "tsc -p a.json"`, `concurrently "tsc -p
//! a.json" vite`) is read as a script of its own.
//!
//! **Unsure, never narrower.** The programs read here are, with the default project, the only
//! judges of `Ask::Rejected`: a compiler run read wrong takes a judge away and makes a rejected
//! file look accepted. So any compiler invocation not resolved to a config in a known directory
//! makes the runs unsure ([`Script::runs_unsure`]), and every program judges:
//! - the directory it runs in may not be the `package.json`'s: a `cd` before it, an option
//!   that moves it (`--dir`, `-C`, `--prefix`, `--cwd`, `--filter`, `--recursive`,
//!   `--workspace`), or any word before it that is not a runner known to run it as it is
//!   ([`RUNNERS`]: `yarn workspace web tsc`, `lerna exec -- tsc`, `nx exec -- tsc`);
//! - a word of the command is not plain (`tsc $FLAGS`, `x.json^`), it passes a response file
//!   (`@args`) or source files (`tsc a.ts`: a program no config describes);
//! - a compiler is named inside a quoted word that is not read as a command line (`echo "tsc"`,
//!   `tsc-watch --onSuccess "tsc -p b.json"`);
//! - and, checked by the caller, a config it names does not exist from the `package.json`'s
//!   directory (it ran elsewhere).
//!
//! Other scripts are read wherever they call the compiler, so `pnpm run "/^dev:.*/"` or `npm
//! run check` read nothing themselves: the scripts they run are read on their own.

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
    /// The paths passed to `-p`/`--project` (one) or `-b`/`--build` (the plain words that are
    /// no option after it, to the command's end), with any number of dashes, whatever the command, and the response files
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
                    '$' | '`' | '*' | '?' | '[' | ']' | '{' | '}' | '~' | '%' | '!' | '\\' | '^'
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

/// What may come before a compiler in a command it runs in the `package.json`'s directory:
/// package managers' and environment tools' programs that run the next one as it is (`npx tsc`,
/// `pnpm exec tsc`, `cross-env CI=1 tsc`, `dotenv -e .env -- tsc`). Any other word before the
/// compiler (`yarn workspace web tsc`, `lerna exec -- tsc`, `nx exec -- tsc`, `yarn workspaces
/// foreach -A exec tsc`) may run it elsewhere: unsure.
const RUNNERS: [&str; 17] = [
    "npx",
    "pnpx",
    "pnpm",
    "yarn",
    "npm",
    "bun",
    "bunx",
    "exec",
    "dlx",
    "x",
    "run",
    "cross-env",
    "cross-env-shell",
    "dotenv",
    "env",
    "time",
    "node",
];

/// Shells whose `-c` runs the next word as a command line (`sh -c "tsc -p x.json"`).
const SHELLS: [&str; 4] = ["sh", "bash", "zsh", "dash"];

/// Whether `word` is an option that may run the next command elsewhere ([`ELSEWHERE`], a
/// `--filter…`).
fn moves(word: &str) -> bool {
    option(word).is_some_and(|(flag, _)| {
        let dashed = format!("{}{flag}", if word.starts_with("--") { "--" } else { "-" });
        ELSEWHERE.contains(&dashed.as_str()) || flag.starts_with("filter")
    })
}

/// Whether `before`, the words before a compiler, leave it in the `package.json`'s directory:
/// each is plain and an environment assignment, `--`, an option that does not move it
/// ([`moves`]), the value of `npx -p`/`--package` or `dotenv -e`, or one of [`RUNNERS`].
fn runs_here(before: &[(String, bool)]) -> bool {
    let mut value = false;
    before.iter().all(|(word, plain)| {
        let after_option = std::mem::take(&mut value);
        if !plain || moves(word) {
            return false;
        }
        if is_assignment(word) || word == "--" {
            return true;
        }
        if let Some((flag, inline)) = option(word) {
            value = inline.is_none() && matches!(flag.as_str(), "p" | "package" | "e");
            return true;
        }
        after_option || RUNNERS.contains(&program(word).as_str())
    })
}

/// Whether the command line `words[index]` holds runs as a script of its own in the same
/// directory: `sh -c "…"` (the word right after `-c`), or any plain argument of `concurrently`
/// (run as it is, through [`RUNNERS`]) when no option of it moves it (`--cwd`).
fn runs_nested(words: &[(String, bool)], index: usize) -> bool {
    let start = words
        .iter()
        .position(|(word, _)| !is_assignment(word))
        .unwrap_or(words.len());
    if index == start + 2
        && SHELLS.contains(&program(&words[start].0).as_str())
        && words[start + 1].0 == "-c"
    {
        return true;
    }
    let before = &words[..index];
    let Some(at) = before
        .iter()
        .position(|(word, _)| program(word) == "concurrently")
    else {
        return false;
    };
    runs_here(&before[..at])
        && before[at + 1..]
            .iter()
            .all(|(word, plain)| *plain && !moves(word))
}

/// Reads `script` (a `package.json` script in `directory`): see [`Script`].
///
/// **Never a narrower veto set by mistake.** The programs read here are the only ones, with
/// the default project, that may veto a file for `Ask::Rejected`, so a compiler run whose
/// program is misread silently takes a judge away. Any compiler invocation this cannot resolve
/// to a config in a known directory (a runner that may move it, a word that may expand, a
/// compiler inside a quoted argument it does not parse, a config that does not exist where it
/// is read: [`crate::programs`]) makes the runs unsure, so every program judges.
pub(crate) fn read(script: &str, directory: &Path) -> Script {
    let mut found = Script {
        certain: true,
        ..Script::default()
    };
    let mut response = false;
    let mut moved = false;
    for words in commands(script) {
        // The paths passed to `-p`/`-b` and the response files, whatever the command: `-p`
        // takes the next word, `-b` every plain word after it (`tsc -b --verbose a.json`).
        let push = |found: &mut Script, (value, plain): &(String, bool)| {
            if *plain {
                found.projects.push(value.clone());
            } else {
                found.certain = false;
            }
        };
        let mut build = false;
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
                if build {
                    push(&mut found, word);
                }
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
                ("b" | "build", None) => build = true,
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
        // A word that holds a whole command line (`concurrently "tsc -p a.json" vite`, `sh -c
        // "tsc -p a.json"`) or may expand to one (`sh -c 'tsc'`, `$(npm bin)/tsc`): one run here
        // as it is ([`runs_nested`]), plain, is read as a script; any other (`echo "tsc"`,
        // `tsc-watch --onSuccess "tsc -p b.json"`) may run a compiler unread.
        for (index, (word, plain)) in words.iter().enumerate() {
            if (*plain && !word.contains(char::is_whitespace))
                || !names_compiler(&word.to_ascii_lowercase())
            {
                continue;
            }
            if *plain && !moved && runs_nested(&words, index) {
                let nested = read(word, directory);
                found.runs_unsure |= nested.runs_unsure;
                found.runs.extend(nested.runs);
                found.projects.extend(nested.projects);
                found.certain &= nested.certain;
            } else {
                found.runs_unsure = true;
            }
        }
        let Some(compiler) = words
            .iter()
            .position(|(word, _)| !word.contains(char::is_whitespace) && is_compiler(word))
        else {
            continue;
        };
        if moved || !runs_here(&words[..compiler]) {
            found.runs_unsure = true;
            continue;
        }
        let after = &words[compiler + 1..];
        // `tsc -b` builds every plain word that is no option, wherever it sits.
        let build = after
            .iter()
            .any(|(word, _)| matches!(option(word), Some((flag, None)) if flag == "b" || flag == "build"));
        let mut runs = Vec::new();
        let mut at = 0;
        while at < after.len() {
            let (word, plain) = &after[at];
            at += 1;
            if !plain || word.starts_with('@') {
                found.runs_unsure = true;
                break;
            }
            match option(word) {
                Some(_) if build => {}
                Some((flag, Some(value))) if flag == "project" || flag == "p" => {
                    runs.push(Run::Config(value.to_owned()));
                }
                Some((flag, None)) if flag == "p" || flag == "project" => match after.get(at) {
                    Some((value, true)) => {
                        runs.push(Run::Config(value.clone()));
                        at += 1;
                    }
                    _ => found.runs_unsure = true,
                },
                Some(_) => {}
                None if build => runs.push(Run::Config(word.clone())),
                None if is_source_file(word) => found.runs_unsure = true,
                None => {}
            }
        }
        if runs.is_empty() {
            runs.push(if build {
                Run::Config(".".to_owned())
            } else {
                Run::Nearest
            });
        }
        found.runs.extend(runs);
    }
    found.certain &= !response;
    found
}

/// What one script says of the runs of Vite ([`vite`]).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ViteScript {
    /// Some command runs `vite`.
    pub runs: bool,
    /// Some command may run `vite` somewhere else than the `package.json`'s directory, or with
    /// another root or config: a `cd` before it, a runner option that moves it (`--dir`, `-C`,
    /// `--prefix`, `--cwd`, `--filter`, `--workspace`, `-r`), a word before it no runner known
    /// to run it as it is, a word of its command that is not plain, a positional argument (its
    /// root), `--root`, `--config`/`-c`, or `vite` inside a quoted word not read as a command
    /// line of its own (`concurrently` and `sh -c` are read).
    pub unsure: bool,
    /// Some `vite` command passes `--ssr` (with an entry or not): it replaces the config's
    /// `build.ssr`.
    pub ssr: bool,
}

/// Vite's command-line flags that take no value (`cac` declares them boolean, so the word after
/// one is an argument of its own; every other flag takes the next word that is no option).
const VITE_BOOLEAN_FLAGS: [&str; 9] = [
    "clearscreen",
    "cors",
    "strictport",
    "force",
    "emptyoutdir",
    "watch",
    "w",
    "app",
    "profile",
];

/// Whether `lower` (a word, lower-cased) may hold a command running `vite`: some word of it is
/// the program.
fn names_vite(lower: &str) -> bool {
    lower.contains("vite")
        && lower
            .split(|c: char| {
                c.is_whitespace() || matches!(c, '"' | '\'' | ';' | '&' | '|' | '(' | ')')
            })
            .any(|word| program(word) == "vite")
}

/// Reads `script` (a `package.json` script) for its runs of Vite: see [`ViteScript`]. Unsure is
/// never narrower: a run this cannot place in the `package.json`'s directory with Vite's own
/// root and config is unsure.
pub(crate) fn vite(script: &str) -> ViteScript {
    let mut found = ViteScript::default();
    let mut moved = false;
    for words in commands(script) {
        let first = words
            .iter()
            .find(|(word, _)| !is_assignment(word))
            .map(|(word, _)| program(word));
        if matches!(first.as_deref(), Some("cd" | "pushd" | "popd")) {
            moved = true;
        }
        // A quoted command line naming Vite: read as a script of its own where it runs as it
        // is, here; anywhere else unsure.
        let mut nested_at = Vec::new();
        for (index, (word, plain)) in words.iter().enumerate() {
            if !names_vite(&word.to_ascii_lowercase()) {
                continue;
            }
            let nested = index > 0 && *plain && !moved && runs_nested(&words, index);
            if *plain && !word.contains(char::is_whitespace) && !nested {
                // The program itself, read below.
                continue;
            }
            nested_at.push(index);
            if nested {
                let nested = vite(word);
                found.runs |= nested.runs;
                found.unsure |= nested.unsure;
                found.ssr |= nested.ssr;
            } else {
                found.unsure = true;
            }
        }
        let Some(at) = words.iter().enumerate().position(|(index, (word, _))| {
            !nested_at.contains(&index)
                && !word.contains(char::is_whitespace)
                && program(word) == "vite"
        }) else {
            continue;
        };
        found.runs = true;
        if moved || !runs_here(&words[..at]) {
            found.unsure = true;
            continue;
        }
        let mut arguments = words[at + 1..].iter().peekable();
        let mut first = true;
        while let Some((word, plain)) = arguments.next() {
            if !plain {
                found.unsure = true;
                break;
            }
            let subcommand = first
                && matches!(
                    word.as_str(),
                    "dev" | "serve" | "build" | "preview" | "optimize"
                );
            first = false;
            if subcommand {
                continue;
            }
            match option(word) {
                Some((flag, value)) => {
                    match flag.as_str() {
                        "root" | "config" | "c" => {
                            found.unsure = true;
                            break;
                        }
                        "ssr" => found.ssr = true,
                        _ => {}
                    }
                    // A flag's value: the next word that is no option, unless the flag takes
                    // none (or is negated, `--no-x`).
                    let boolean =
                        VITE_BOOLEAN_FLAGS.contains(&flag.as_str()) || flag.starts_with("no-");
                    if value.is_none()
                        && !boolean
                        && arguments
                            .peek()
                            .is_some_and(|(next, _)| option(next).is_none())
                    {
                        arguments.next();
                    }
                }
                // `--`, or a positional argument (Vite's root).
                None => {
                    found.unsure = true;
                    break;
                }
            }
        }
    }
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
        // A quoted operator is a word; a compiler in a word not read as a command is unsure.
        let found = read_here(r#"echo "a && tsc -p x.json""#);
        assert!(found.runs.is_empty());
        assert!(found.runs_unsure);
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
            // Runners that move the compiler without an option saying so.
            "yarn workspace web tsc -p tsconfig.strict.json",
            "lerna exec -- tsc -p tsconfig.strict.json",
            "yarn workspaces foreach -A exec tsc -p tsconfig.strict.json",
            "nx exec -- tsc -p tsconfig.strict.json",
            "npx --yes lerna exec -- tsc",
            "yarn -s workspace web tsc",
            "env -C app tsc",
            // `cmd.exe` strips the `^`.
            "tsc -p tsconfig.strict.json^",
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

    #[test]
    fn builds_take_every_word() {
        for script in [
            "tsc -b --verbose tsconfig.strict.json",
            "tsc -b --force tsconfig.strict.json",
            "tsc --build --verbose tsconfig.strict.json --dry",
        ] {
            let found = read_here(script);
            assert_eq!(found.runs, [config("tsconfig.strict.json")], "{script}");
            assert_eq!(found.projects, ["tsconfig.strict.json"], "{script}");
            assert!(!found.runs_unsure, "{script}");
        }
        let found = read_here("tsc -b a.json --verbose b.json");
        assert_eq!(found.runs, [config("a.json"), config("b.json")]);
        // A word after a value option is read as a project: missing, the caller is unsure.
        let found = read_here("tsgo -b --builders 4");
        assert_eq!(found.runs, [config("4")]);
        // `-p` followed by other flags, and `--project=`.
        let found = read_here("tsc -p tsconfig.strict.json --noEmit --pretty");
        assert_eq!(found.runs, [config("tsconfig.strict.json")]);
        let found = read_here("tsc --noEmit --project=tsconfig.strict.json --pretty");
        assert_eq!(found.runs, [config("tsconfig.strict.json")]);
    }

    #[test]
    fn quoted_command_lines() {
        // Read as scripts of their own.
        for script in [
            r#"concurrently "tsc -p tsconfig.strict.json" "vite""#,
            r#"concurrently "vite" "tsc -p tsconfig.strict.json""#,
            r#"npx concurrently -k "tsc -p tsconfig.strict.json" vite"#,
            r#"sh -c "tsc -p tsconfig.strict.json""#,
            r#"CI=1 bash -c "tsc -p tsconfig.strict.json && echo ok""#,
        ] {
            let found = read_here(script);
            assert_eq!(found.runs, [config("tsconfig.strict.json")], "{script}");
            assert!(!found.runs_unsure, "{script}");
        }
        // Not read: unsure.
        for script in [
            r#"concurrently --cwd app "tsc -p tsconfig.strict.json""#,
            r#"cd app && sh -c "tsc -p tsconfig.strict.json""#,
            r#"sh -c "tsc -p $CONFIG""#,
            r#"sh -c 'tsc -p tsconfig.strict.json'"#,
            r#"sh -x -c "tsc -p tsconfig.strict.json""#,
            r#"tsc-watch --onSuccess "tsc -p tsconfig.strict.json""#,
            r#"npm-run-all --names "tsc check" a"#,
        ] {
            assert!(read_here(script).runs_unsure, "{script}");
        }
        // A quoted word that is a whole path ending in a compiler's name is no compiler.
        let found = read_here(r#"echo "tsc -p x/tsc""#);
        assert!(found.runs.is_empty());
    }

    #[test]
    fn runners_that_stay_here() {
        for script in [
            "NODE_OPTIONS=--max-old-space-size=4096 npx tsc -p a.json",
            "npx -p typescript tsc -p a.json",
            "npx --package=typescript@5 -- tsc -p a.json",
            "dotenv -e .env -- tsc -p a.json",
            "cross-env CI=1 tsc -p a.json",
            "pnpm exec tsc -p a.json",
            "yarn tsc -p a.json",
            "bunx tsc -p a.json",
            "node node_modules/typescript/bin/tsc -p a.json",
        ] {
            let found = read_here(script);
            assert_eq!(found.runs, [config("a.json")], "{script}");
            assert!(!found.runs_unsure, "{script}");
        }
    }

    #[test]
    fn vite_runs() {
        let here = |script: &str| vite(script);
        for script in [
            "vite",
            "vite build",
            "vite build && tsc --noEmit",
            "vite --port=3000",
            "vite --port 3000 --open",
            "vite build --sourcemap inline --minify terser",
            "vite build --emptyOutDir",
            "vite preview --strictPort",
            "npx vite build",
            "pnpm exec vite",
            "node_modules/.bin/vite --mode staging",
            "cross-env NODE_ENV=production vite build",
            "concurrently \"vite\" \"tsc -w\"",
            "sh -c \"vite build\"",
        ] {
            let found = here(script);
            assert!(
                found.runs && !found.unsure && !found.ssr,
                "{script}: {found:?}"
            );
        }
        // Elsewhere, or another root or config (opus-pr139-fix C2).
        for script in [
            "cd web && vite",
            "cd web; vite build",
            "pnpm --dir web exec vite",
            "npm --prefix web exec vite",
            "yarn --cwd web vite",
            "pnpm --filter web exec vite",
            "pnpm -C web vite",
            "yarn workspace web vite",
            "vite web",
            "vite build web",
            "vite --root web",
            "vite --root=web",
            "vite -c vite.config.e2e.ts",
            "vite --config other.ts",
            "vite --emptyOutDir dist",
            "vite $ROOT",
            "concurrently \"vite --root admin\"",
            "concurrently --cwd web \"vite\"",
            "echo \"vite\"",
            "bash -c 'vite build'",
        ] {
            let found = here(script);
            assert!(found.unsure, "{script}: {found:?}");
        }
        // `--ssr` replaces the config's `build.ssr`, with an entry or not.
        for script in [
            "vite build --ssr src/other.js",
            "vite build --ssr",
            "vite build --ssr=src/other.js",
            "vite build && vite build --ssr src/entry-server.tsx --outDir dist/server",
        ] {
            let found = here(script);
            assert!(
                found.runs && !found.unsure && found.ssr,
                "{script}: {found:?}"
            );
        }
        // No Vite.
        assert_eq!(here("node server.js"), ViteScript::default());
        assert_eq!(here("pnpm --filter web dev"), ViteScript::default());
    }
}
