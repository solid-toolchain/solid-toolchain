//! The mapper process's loop: read frames, dispatch, answer.
//!
//! The host calls `transform` concurrently from its file loader's workers over one connection
//! and matches responses by id, so `transform` jobs run on a fixed pool of threads and are
//! answered as they finish, out of order. `initialize`, `openProject` and `closeProject` are
//! answered on the reader thread, in order, so a project is open before any of its transforms
//! is read. One writer, behind a mutex, writes whole frames.

use std::io::{self, BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::framing::{read_frame, write_frame};
use crate::protocol::{
    CloseProjectParams, InitializeParams, InitializeResult, OpenProjectParams, OpenProjectResult,
    RpcError, TransformParams, TransformResult,
};

/// A content mapper. Shared by every worker thread.
pub trait Mapper: Send + Sync {
    fn initialize(&self, params: InitializeParams) -> Result<InitializeResult, RpcError>;
    fn open_project(&self, params: OpenProjectParams) -> Result<OpenProjectResult, RpcError>;
    /// Never return an error for user input: report it as a mapper diagnostic with a stub
    /// module (see [`RpcError`]).
    fn transform(&self, params: TransformParams) -> Result<Arc<TransformResult>, RpcError>;
    fn close_project(&self, params: CloseProjectParams);
}

/// How [`serve`] runs.
#[derive(Clone, Copy, Debug)]
pub struct ServeOptions {
    /// `transform` worker threads; at least 1.
    pub threads: usize,
}

impl Default for ServeOptions {
    fn default() -> Self {
        Self {
            threads: std::thread::available_parallelism().map_or(4, |n| n.get()),
        }
    }
}

#[derive(Serialize)]
struct Response<'a, T: Serialize> {
    jsonrpc: &'static str,
    id: &'a Value,
    result: T,
}

#[derive(Serialize)]
struct ErrorObject<'a> {
    code: i64,
    message: &'a str,
}

#[derive(Serialize)]
struct ErrorResponse<'a> {
    jsonrpc: &'static str,
    id: &'a Value,
    error: ErrorObject<'a>,
}

fn encode_result<T: Serialize>(id: &Value, result: Result<T, RpcError>) -> Vec<u8> {
    let encoded = match &result {
        Ok(result) => serde_json::to_vec(&Response {
            jsonrpc: "2.0",
            id,
            result,
        }),
        Err(error) => serde_json::to_vec(&ErrorResponse {
            jsonrpc: "2.0",
            id,
            error: ErrorObject {
                code: error.code,
                message: &error.message,
            },
        }),
    };
    encoded.unwrap_or_else(|error| {
        serde_json::to_vec(&ErrorResponse {
            jsonrpc: "2.0",
            id,
            error: ErrorObject {
                code: RpcError::INTERNAL_ERROR,
                message: &format!("cannot encode the response: {error}"),
            },
        })
        .expect("an error response encodes")
    })
}

fn params<T: DeserializeOwned + Default>(params: Option<Value>) -> Result<T, RpcError> {
    match params {
        None | Some(Value::Null) => Ok(T::default()),
        Some(value) => serde_json::from_value(value)
            .map_err(|error| RpcError::new(RpcError::INVALID_PARAMS, error.to_string())),
    }
}

fn guarded<T>(call: impl FnOnce() -> Result<T, RpcError>) -> Result<T, RpcError> {
    catch_unwind(AssertUnwindSafe(call)).unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<&str>()
            .map(|message| (*message).to_string())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".into());
        Err(RpcError::internal(format!("mapper panicked: {message}")))
    })
}

struct Job {
    id: Value,
    params: Option<Value>,
}

/// Serves `mapper` until the end of `input` (the host closing stdin), then waits for the
/// transforms in flight and returns. A framing error (no `Content-Length`, a truncated frame)
/// ends the loop with that error; a body that is not JSON gets a parse-error response.
pub fn serve<M, R, W>(mapper: &M, input: R, output: W, options: ServeOptions) -> io::Result<()>
where
    M: Mapper,
    R: BufRead,
    W: Write + Send,
{
    let output = Mutex::new(output);
    let send = |body: &[u8]| -> io::Result<()> {
        let mut output = output.lock().unwrap_or_else(|poison| poison.into_inner());
        write_frame(&mut *output, body)
    };
    let (jobs, queue) = mpsc::channel::<Job>();
    let queue = Mutex::new(queue);
    std::thread::scope(|scope| {
        for _ in 0..options.threads.max(1) {
            scope.spawn(|| {
                loop {
                    let job = {
                        let queue = queue.lock().unwrap_or_else(|poison| poison.into_inner());
                        queue.recv()
                    };
                    let Ok(job) = job else { return };
                    let result =
                        guarded(|| mapper.transform(params::<TransformParams>(job.params)?));
                    // A closed output means the host is gone; nothing to report to.
                    let _ = send(&encode_result(&job.id, result));
                }
            });
        }
        let result = read_loop(mapper, input, &send, &jobs);
        drop(jobs);
        result
    })
}

fn read_loop<M: Mapper>(
    mapper: &M,
    mut input: impl BufRead,
    send: &impl Fn(&[u8]) -> io::Result<()>,
    jobs: &mpsc::Sender<Job>,
) -> io::Result<()> {
    while let Some(body) = read_frame(&mut input)? {
        let message: Value = match serde_json::from_slice(&body) {
            Ok(message) => message,
            Err(error) => {
                send(&encode_result::<()>(
                    &Value::Null,
                    Err(RpcError::new(RpcError::PARSE_ERROR, error.to_string())),
                ))?;
                continue;
            }
        };
        let Value::Object(mut message) = message else {
            send(&encode_result::<()>(
                &Value::Null,
                Err(RpcError::new(RpcError::INVALID_REQUEST, "not an object")),
            ))?;
            continue;
        };
        let Some(Value::String(method)) = message.remove("method") else {
            // A response to a request we never send, or junk: ignore.
            continue;
        };
        let request_params = message.remove("params");
        // Notifications (no id) get no answer and have no effect.
        let id = match message.remove("id") {
            None | Some(Value::Null) => continue,
            Some(id) => id,
        };
        let body = match method.as_str() {
            "transform" => {
                jobs.send(Job {
                    id,
                    params: request_params,
                })
                .expect("workers live while the reader runs");
                continue;
            }
            "initialize" => {
                encode_result(&id, guarded(|| mapper.initialize(params(request_params)?)))
            }
            "openProject" => encode_result(
                &id,
                guarded(|| mapper.open_project(params(request_params)?)),
            ),
            "closeProject" => encode_result(
                &id,
                guarded(|| {
                    mapper.close_project(params(request_params)?);
                    Ok(Value::Null)
                }),
            ),
            other => encode_result::<()>(
                &id,
                Err(RpcError::new(
                    RpcError::METHOD_NOT_FOUND,
                    format!("Unknown method: {other}"),
                )),
            ),
        };
        send(&body)?;
    }
    Ok(())
}
