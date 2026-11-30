//! `solid-tsrx-mapper`: the process tsrs starts for `.tsrx` files (`package.json`
//! `typescript.contentMapper.exec`). JSON-RPC over stdin/stdout; exits 0 when stdin closes.
//!
//! Flags: `--threads <n>` (transform workers; default: available parallelism), `--stats`
//! (a summary on stderr at exit; also `SOLID_TSRX_MAPPER_STATS=1`), `--version`, and
//! `--transform <file>...` (no server: print each file's transform result as one line of JSON
//! and exit; for debugging and for tests).

use std::io::{self, BufReader, BufWriter};
use std::process::ExitCode;

use solid_tsrx_mapper::TsrxMapper;
use ts_content_mapper::{ServeOptions, serve};

fn main() -> ExitCode {
    let mut options = ServeOptions::default();
    let mut stats = std::env::var_os("SOLID_TSRX_MAPPER_STATS").is_some_and(|value| value != "0");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--threads" => match args.next().and_then(|value| value.parse().ok()) {
                Some(threads) => options.threads = threads,
                None => {
                    eprintln!("solid-tsrx-mapper: --threads needs a number");
                    return ExitCode::from(2);
                }
            },
            "--stats" => stats = true,
            "--transform" => {
                let files = args.by_ref().collect::<Vec<_>>();
                if files.is_empty() {
                    eprintln!("solid-tsrx-mapper: --transform needs a file");
                    return ExitCode::from(2);
                }
                for file in files {
                    let content = match std::fs::read_to_string(&file) {
                        Ok(content) => content,
                        Err(error) => {
                            eprintln!("solid-tsrx-mapper: {file}: {error}");
                            return ExitCode::FAILURE;
                        }
                    };
                    let (result, _) = solid_tsrx_mapper::transform_tsrx(&file, &content);
                    println!(
                        "{}",
                        serde_json::to_string(&result).expect("a transform result serializes")
                    );
                }
                return ExitCode::SUCCESS;
            }
            "--version" => {
                println!("solid-tsrx-mapper {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("solid-tsrx-mapper: unknown argument {other:?}");
                return ExitCode::from(2);
            }
        }
    }
    let mapper = TsrxMapper::new();
    let result = serve(
        &mapper,
        BufReader::with_capacity(1 << 16, io::stdin().lock()),
        BufWriter::with_capacity(1 << 16, io::stdout()),
        options,
    );
    if stats {
        eprintln!("{}", mapper.stats.summary());
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("solid-tsrx-mapper: {error}");
            ExitCode::FAILURE
        }
    }
}
