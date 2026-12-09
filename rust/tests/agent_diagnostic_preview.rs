//! Public MCP contract for opt-in diagnostic excerpts. Never reads a user's config.
mod common;
use common::agent::{NO_CONFIG, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn rpc(tool: &str, args: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{tool}","arguments":{args}}}}}"#
    )
}
fn responses(requests: &[String]) -> Vec<json::Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sharky"))
        .args(["agent", "--mcp", "--no-config"])
        .env("SHARKY_CONFIG", NO_CONFIG)
        .env("PATH", common::tool_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for req in requests {
        writeln!(stdin, "{req}").unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let lines: Vec<_> = output
        .stdout
        .split(|&b| b == b'\n')
        .filter(|s| !s.is_empty())
        .map(|s| json::parse_line(s).unwrap().get("result").unwrap().clone())
        .collect();
    assert_eq!(lines.len(), requests.len());
    lines
}
fn payload(res: &json::Value) -> &json::Value {
    assert_eq!(
        res.get("isError").and_then(|v| v.as_bool()),
        Some(false),
        "{res:?}"
    );
    res.get("structuredContent").unwrap()
}
fn string<'a>(val: &'a json::Value, key: &str) -> &'a str {
    val.get(key).unwrap().as_str().unwrap()
}
#[test]
fn foreground_preview_and_raw_paging_on_both_tools() {
    let mut calls = vec![rpc("sharky_session_open", r#"{"session_id":"work"}"#)];
    let command = r#""command":"printf 'noise\\nFAILED tests/p.py::test_x - AssertionError\\n'; printf 'noise\\nerror[E0425]: missing paint\\n  --> src/p.rs:2:3\\n' >&2; false""#;
    for (name, prefix) in [
        ("sharky_exec", ""),
        (
            "sharky_session_exec",
            r#""session_id":"work","isolated":true,"#,
        ),
    ] {
        calls.push(rpc(name,&format!(r#"{{{prefix}{command},"output":{{"preview":"diagnostic","parse":"cargo","head_lines":1,"max_bytes":110}}}}"#)));
        calls.push(rpc(
            "sharky_read_capture",
            &format!(
                r#"{{{}"capture_id":"cap-1","stream":"stderr","line_start":2,"line_count":1}}"#,
                if prefix.is_empty() {
                    ""
                } else {
                    r#""session_id":"work","#
                }
            ),
        ));
    }
    let res = responses(&calls);
    for i in [1, 3] {
        let r = payload(&res[i]);
        let out = string(r, "stdout");
        let err = string(r, "stderr");
        assert!(
            out.starts_with("stdout:L2 FAILED tests/p.py::test_x"),
            "{out:?}"
        );
        assert!(
            err.starts_with("stderr:L2 error[E0425]")
                && err.contains("stderr:L3   --> src/p.rs:2:3"),
            "{err:?}"
        );
        assert!(out.len() <= 110 && err.len() <= 110);
        assert_eq!(r.get("status").unwrap().as_i64(), Some(1));
        assert!(r.get("parsed").unwrap().encode().contains("src/p.rs:2:3"));
        assert_eq!(
            string(payload(&res[i + 1]), "data").trim_end(),
            "error[E0425]: missing paint"
        );
    }
}
#[test]
fn unchanged_default_success_unknown_binary_and_small_budget() {
    let res = responses(&[
        rpc(
            "sharky_exec",
            r#"{"command":"printf 'error[E0425]: example'; false"}"#,
        ),
        rpc(
            "sharky_exec",
            r#"{"command":"printf 'error[E0425]: example'","output":{"preview":"diagnostic"}}"#,
        ),
        rpc(
            "sharky_exec",
            r#"{"command":"printf 'unknown failure'; false","output":{"preview":"diagnostic","max_bytes":7}}"#,
        ),
        rpc(
            "sharky_exec",
            r#"{"command":"printf '\\377'; false","output":{"preview":"diagnostic"}}"#,
        ),
        rpc(
            "sharky_exec",
            r#"{"command":"printf 'error[E0123]: hi'; false","output":{"preview":"diagnostic","max_bytes":2}}"#,
        ),
    ]);
    for i in [0, 1] {
        assert_eq!(string(payload(&res[i]), "stdout"), "error[E0425]: example");
    }
    assert_eq!(string(payload(&res[2]), "stdout"), "unknown");
    assert_eq!(string(payload(&res[3]), "stdout_encoding"), "base64");
    assert_eq!(string(payload(&res[4]), "stdout"), "er");
}
#[test]
fn discovery_and_validation_reject_unsupported_inputs() {
    let mut calls = vec![r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#.into()];
    for arg in [
        r#"{"preview":""}"#,
        r#"{"preview":true}"#,
        r#"{"preview":"diagnostic","grep":"x"}"#,
    ] {
        calls.push(rpc(
            "sharky_exec",
            &format!(r#"{{"command":"true","output":{arg}}}"#),
        ));
    }
    for tool in ["sharky_parallel", "sharky_workflow"] {
        calls.push(rpc(
            tool,
            r#"{"tasks":[{"id":"a","command":"true","output":{"preview":"diagnostic"}}]}"#,
        ));
    }
    let res = responses(&calls);
    for name in ["sharky_exec", "sharky_session_exec"] {
        let tool = res[0]
            .get("tools")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .find(|t| string(t, "name") == name)
            .unwrap();
        let props = tool.get("inputSchema").unwrap().get("properties").unwrap();
        assert!(
            props
                .get("output")
                .unwrap()
                .get("properties")
                .unwrap()
                .get("preview")
                .unwrap()
                .encode()
                .contains("diagnostic")
        );
    }
    for r in &res[1..] {
        assert_eq!(
            r.get("isError").and_then(|v| v.as_bool()),
            Some(true),
            "{r:?}"
        );
    }
}

#[test]
fn reports_retained_prefix_without_claiming_a_diagnostic_beyond_it() {
    let req = rpc(
        "sharky_exec",
        r#"{"command":"head -c 4194304 /dev/zero | tr '\\000' x; printf '\\nerror[E0001]: outside retained prefix\\n'; false","output":{"preview":"diagnostic","max_bytes":16}}"#,
    );
    let res = responses(&[req]);
    let r = payload(&res[0]);
    assert_eq!(string(r, "stdout"), "xxxxxxxxxxxxxxxx");
    assert!(r.get("stdout_bytes").unwrap().as_i64().unwrap() > 4 * 1024 * 1024);
    assert_eq!(
        r.get("preview_prefix_only").unwrap().encode(),
        r#"["stdout"]"#
    );
}
