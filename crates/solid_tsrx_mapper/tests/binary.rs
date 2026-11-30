//! The `solid-tsrx-mapper` binary over pipes, with the messages tsrs sends: several transforms
//! in flight at once (answered by id), a cached repeat, a parse error, then EOF exits 0.

use std::io::{BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use ts_content_mapper::framing::{read_frame, write_frame};

fn send(stdin: &mut impl Write, message: Value) {
    write_frame(stdin, message.to_string().as_bytes()).unwrap();
}

#[test]
fn serves_tsrs_over_stdio() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_solid-tsrx-mapper"))
        .args(["--threads", "4", "--stats"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let good = "export function Rows(props: { rows: number[] }) @{\n  <ul>\n    @for (const row of props.rows) {\n      <li>{row.toFixed(1)}</li>\n    }\n  </ul>\n}\n";
    let bad = "export function Bad() @{\n  <div>{1 +}</div>\n}\n";
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"positionEncodings":["utf-8","utf-16"]}}),
    );
    send(
        &mut stdin,
        json!({"jsonrpc":"2.0","id":2,"method":"openProject","params":{"configFileName":"/p/tsconfig.json","projectHandle":"1","compilerOptions":{}}}),
    );
    let transform = |id: u64, file: &str, content: &str| json!({"jsonrpc":"2.0","id":id,"method":"transform","params":{"fileName":file,"content":content,"projectHandle":"1"}});
    // Two in flight at once; the repeat only after both are answered, so it hits the cache.
    send(&mut stdin, transform(10, "/p/Rows.tsrx", good));
    send(&mut stdin, transform(11, "/p/Bad.tsrx", bad));
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut responses = Vec::new();
    let mut read = |count: Option<usize>, responses: &mut Vec<Value>| {
        while count.is_none_or(|count| responses.len() < count) {
            let Some(body) = read_frame(&mut stdout).unwrap() else {
                break;
            };
            responses.push(serde_json::from_slice::<Value>(&body).unwrap());
        }
    };
    read(Some(4), &mut responses);
    send(&mut stdin, transform(12, "/p/Rows.tsrx", good));
    drop(stdin);
    read(None, &mut responses);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let stats = String::from_utf8(output.stderr).unwrap();
    assert!(
        stats.contains("3 transforms (1 cached, 1 with diagnostics)"),
        "{stats}"
    );

    assert_eq!(responses.len(), 5);
    let by_id = |id: u64| responses.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!(
        by_id(1)["result"],
        json!({"positionEncoding":"utf-8","diagnosticSource":"solid-tsrx"})
    );
    assert_eq!(by_id(2)["result"], json!({}));
    let rows = &by_id(10)["result"];
    assert_eq!(rows["extension"], ".tsx");
    assert!(rows["text"].as_str().unwrap().contains("__tsrx_For"));
    assert!(rows.get("diagnostics").is_none());
    assert_eq!(by_id(12)["result"], *rows);
    let bad_result = &by_id(11)["result"];
    assert_eq!(bad_result["text"], "export {};\n");
    assert_eq!(bad_result["mappings"], json!([]));
    assert_eq!(bad_result["diagnostics"][0]["code"], 1);
}
