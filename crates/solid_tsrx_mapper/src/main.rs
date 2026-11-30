//! `solid-tsrx-mapper`: the process tsrs starts for `.tsrx` files (`package.json`
//! `typescript.contentMapper.exec`). JSON-RPC over stdin/stdout; exits 0 when stdin closes.
//!
//! Flags: `--threads <n>` (transform workers; default: available parallelism), `--stats`
//! (a summary on stderr at exit; also `SOLID_TSRX_MAPPER_STATS=1`), `--version`.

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
