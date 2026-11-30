//! Black-box: drive `serve` over in-memory pipes with the JSON tsrs sends
//! (`tsrs_contentmapper/src/hostimpl.rs` marshalers) and read back the frames.

use std::io::{BufReader, Read, Write};
use std::sync::{Arc, Condvar, Mutex};

use serde_json::{Value, json};
use ts_content_mapper::framing::{read_frame, write_frame};
use ts_content_mapper::{
    CloseProjectParams, InitializeParams, InitializeResult, Mapper, OpenProjectParams,
    OpenProjectResult, PositionEncoding, RpcError, Segment, ServeOptions, TransformParams,
    TransformResult, serve, validate_result,
};

/// Prefixes a header; `wait` blocks until the response with id 2 has been written.
#[derive(Default)]
struct HeaderMapper {
    released: Mutex<bool>,
    signal: Condvar,
    closed: Mutex<Vec<String>>,
}

const HEADER: &str = "export {};\n";

impl Mapper for HeaderMapper {
    fn initialize(&self, params: InitializeParams) -> Result<InitializeResult, RpcError> {
        assert_eq!(params.position_encodings, ["utf-8", "utf-16"]);
        Ok(InitializeResult {
            position_encoding: PositionEncoding::Utf8,
            diagnostic_source: "test".into(),
        })
    }

    fn open_project(&self, params: OpenProjectParams) -> Result<OpenProjectResult, RpcError> {
        assert_eq!(params.project_handle, "p1");
        Ok(OpenProjectResult::default())
    }

    fn transform(&self, params: TransformParams) -> Result<Arc<TransformResult>, RpcError> {
        match params.content.as_str() {
            "wait" => {
                let mut released = self.released.lock().unwrap();
                while !*released {
                    released = self.signal.wait(released).unwrap();
                }
            }
            "panic" => panic!("boom"),
            _ => {}
        }
        let text = format!("{HEADER}{}", params.content);
        let length = params.content.len() as u32;
        Ok(Arc::new(TransformResult {
            mappings: vec![Segment::verbatim(HEADER.len() as u32, 0, length)],
            text,
            extension: ".ts".into(),
            diagnostics: vec![],
        }))
    }

    fn close_project(&self, params: CloseProjectParams) {
        self.closed.lock().unwrap().push(params.project_handle);
    }
}

struct Trickle(Vec<u8>, usize);

impl Read for Trickle {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = 3.min(buf.len()).min(self.0.len() - self.1);
        buf[..n].copy_from_slice(&self.0[self.1..self.1 + n]);
        self.1 += n;
        Ok(n)
    }
}

fn frames(messages: &[Value], raw: &[&[u8]]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for message in messages {
        write_frame(&mut bytes, message.to_string().as_bytes()).unwrap();
    }
    for body in raw {
        write_frame(&mut bytes, body).unwrap();
    }
    bytes
}

/// Collects the output; releases `wait` once the response with id 2 is written.
struct Output<'m> {
    bytes: Vec<u8>,
    mapper: &'m HeaderMapper,
}

impl Write for Output<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.bytes.extend_from_slice(buf);
        if buf.windows(7).any(|window| window == br#""id":2,"#) {
            *self.mapper.released.lock().unwrap() = true;
            self.mapper.signal.notify_all();
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn run(mapper: &HeaderMapper, input: Vec<u8>, threads: usize) -> Vec<Value> {
    let mut output = Output {
        bytes: Vec::new(),
        mapper,
    };
    serve(
        mapper,
        BufReader::with_capacity(4, Trickle(input, 0)),
        &mut output,
        ServeOptions { threads },
    )
    .unwrap();
    let mut reader = output.bytes.as_slice();
    let mut responses = Vec::new();
    while let Some(body) = read_frame(&mut reader).unwrap() {
        responses.push(serde_json::from_slice(&body).unwrap());
    }
    responses
}

fn transform(id: u64, content: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"transform","params":{
        "fileName":"/p/a.x","content":content,"projectHandle":"p1"}})
}

#[test]
fn speaks_the_lifecycle_tsrs_drives() {
    let mapper = HeaderMapper::default();
    let input = frames(
        &[
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"positionEncodings":["utf-8","utf-16"]}}),
            json!({"jsonrpc":"2.0","id":2,"method":"openProject","params":{
                "configFileName":"/p/tsconfig.json","projectHandle":"p1","compilerOptions":{},
                "futureField":true}}),
            transform(3, "let x: number = 'é';"),
            json!({"jsonrpc":"2.0","id":4,"method":"closeProject","params":{"projectHandle":"p1"}}),
        ],
        &[],
    );
    let mut responses = run(&mapper, input, 1);
    // The worker answers the transform concurrently with the reader's closeProject.
    responses.sort_by_key(|response| response["id"].as_u64());
    assert_eq!(
        responses[0],
        json!({"jsonrpc":"2.0","id":1,"result":{"positionEncoding":"utf-8","diagnosticSource":"test"}})
    );
    assert_eq!(responses[1], json!({"jsonrpc":"2.0","id":2,"result":{}}));
    let content = "let x: number = 'é';";
    assert_eq!(
        responses[2],
        json!({"jsonrpc":"2.0","id":3,"result":{
            "text": format!("{HEADER}{content}"), "extension": ".ts",
            "mappings": [[HEADER.len(), content.len(), 0, content.len(), 0]]}})
    );
    // The result is what our checker accepts.
    let result = TransformResult {
        text: format!("{HEADER}{content}"),
        extension: ".ts".into(),
        mappings: vec![Segment::verbatim(
            HEADER.len() as u32,
            0,
            content.len() as u32,
        )],
        diagnostics: vec![],
    };
    assert_eq!(validate_result(&result, content), Ok(()));
    assert_eq!(responses[3], json!({"jsonrpc":"2.0","id":4,"result":null}));
    assert_eq!(*mapper.closed.lock().unwrap(), ["p1"]);
}

#[test]
fn answers_transforms_out_of_order() {
    let mapper = HeaderMapper::default();
    // 1 blocks until 2 has run: with two workers, 2 must be answered first.
    let input = frames(&[transform(1, "wait"), transform(2, "release")], &[]);
    let responses = run(&mapper, input, 2);
    let ids: Vec<_> = responses
        .iter()
        .map(|r| r["id"].as_u64().unwrap())
        .collect();
    assert_eq!(ids, [2, 1]);
}

#[test]
fn reports_protocol_errors_without_stopping() {
    let mapper = HeaderMapper::default();
    let input = frames(
        &[
            json!({"jsonrpc":"2.0","id":"s","method":"shutdownNow"}),
            json!({"jsonrpc":"2.0","method":"$/notify","params":{}}),
            json!({"jsonrpc":"2.0","id":7,"method":"transform","params":{"content":5}}),
            transform(8, "panic"),
            json!({"jsonrpc":"2.0","id":9,"result":null}),
        ],
        &[b"{not json"],
    );
    let responses = run(&mapper, input, 1);
    assert_eq!(responses.len(), 4, "{responses:#?}");
    // The reader and the worker answer concurrently: look responses up by id.
    let by_id = |id: Value| {
        responses
            .iter()
            .find(|response| response["id"] == id)
            .unwrap_or_else(|| panic!("no response {id}"))
    };
    assert_eq!(by_id(json!("s"))["error"]["code"], -32601);
    assert_eq!(by_id(json!(7))["error"]["code"], -32602);
    assert_eq!(by_id(json!(8))["error"]["code"], -32603);
    assert!(
        by_id(json!(8))["error"]["message"]
            .as_str()
            .unwrap()
            .contains("boom")
    );
    assert_eq!(by_id(Value::Null)["error"]["code"], -32700);
}

#[test]
fn ends_on_a_framing_error() {
    let mapper = HeaderMapper::default();
    let mut output = Vec::new();
    let error = serve(
        &mapper,
        &b"X-Header: 1\r\n\r\n{}"[..],
        &mut output,
        ServeOptions { threads: 1 },
    )
    .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
}
