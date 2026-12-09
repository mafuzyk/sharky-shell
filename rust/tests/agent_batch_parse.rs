//! Exercise the task parser through the same MCP wire clients use.
mod common;

use common::agent::{
    NO_CONFIG,
    json::{self, Value},
};
use std::io::Write;
use std::process::{Command, Stdio};

fn calls(tools: &[(&str, &str)], extra: &[&str]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sharky"))
        .args(["agent", "--mcp", "--no-config"])
        .args(extra)
        .env("SHARKY_CONFIG", NO_CONFIG)
        .env("PATH", common::tool_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for (id, (tool, args)) in tools.iter().enumerate() {
        writeln!(input, r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"{tool}","arguments":{args}}}}}"#).unwrap();
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let responses: Vec<_> = output
        .stdout
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| {
            let v = json::parse_line(l).unwrap();
            let result = v.get("result").unwrap();
            assert_eq!(result.get("isError"), Some(&Value::Bool(false)), "{v:?}");
            result.get("structuredContent").unwrap().clone()
        })
        .collect();
    assert_eq!(responses.len(), tools.len());
    responses
}

fn task<'a>(group: &'a Value, name: &str) -> &'a Value {
    group
        .get("tasks")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t.get("id").and_then(Value::as_str) == Some(name))
        .unwrap()
}

fn parse_parity(tool: &str) {
    let fields = r#""command":"printf 'error[E0425]: missing\\n  --> src/fixture.rs:12:5\\n' >&2; false","output":{"grep":"HIDDEN","max_bytes":1,"parse":"cargo"}"#;
    let single = format!("{{{fields}}}");
    let group =
        format!(r#"{{"tasks":[{{"id":"build",{fields}}},{{"id":"plain","command":"true"}}]}}"#);
    let replies = calls(&[("sharky_exec", &single), (tool, &group)], &[]);
    let wanted = replies[0].get("parsed").unwrap();
    assert!(wanted.encode().contains("src/fixture.rs:12:5"));
    let build = task(&replies[1], "build");
    assert_eq!(build.get("parsed"), Some(wanted));
    assert_eq!(build.get("status"), Some(&Value::Int(1)));
    assert_eq!(build.get("stderr").and_then(Value::as_str), Some(""));
    assert!(build.get("capture_id").and_then(Value::as_str).is_some());
    assert!(task(&replies[1], "plain").get("parsed").is_none());
}

#[test]
fn mcp_parallel_matches_exec_on_raw_diagnostics() {
    parse_parity("sharky_parallel");
}
#[test]
fn mcp_workflow_matches_exec_on_raw_diagnostics() {
    parse_parity("sharky_workflow");
}

#[test]
fn only_final_workflow_attempt_gets_parsed() {
    let dir =
        nix::unistd::mkdtemp(&std::env::temp_dir().join("sharky-batch-parse-XXXXXX")).unwrap();
    let marker = dir.join("once");
    let cmd = format!(
        "if test -f {0}; then echo FINAL; else echo FIRST; touch {0}; false; fi",
        json::quote(marker.to_str().unwrap())
    );
    let args = format!(
        r#"{{"failure_policy":"skip","tasks":[{{"id":"a","command":{},"output":{{"parse":"lines"}},"retry":{{"max_attempts":2,"on":["failure"]}}}},{{"id":"b","command":"false"}},{{"id":"skip","depends_on":["b"],"command":"echo UNREACHED","output":{{"parse":"lines"}}}}]}}"#,
        json::quote(&cmd)
    );
    let res = calls(&[("sharky_workflow", &args)], &[]);
    std::fs::remove_dir_all(dir).unwrap();
    let a = task(&res[0], "a");
    assert_eq!(a.get("attempts"), Some(&Value::Int(2)));
    assert_eq!(
        a.get("parsed").unwrap().get("lines"),
        Some(&Value::Array(vec![Value::String("FINAL".into())]))
    );
    assert!(
        a.get("attempts_detail")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v.get("parsed").is_none())
    );
    let skipped = task(&res[0], "skip");
    assert_eq!(
        skipped.get("state").and_then(Value::as_str),
        Some("skipped")
    );
    assert!(skipped.get("parsed").is_none() && skipped.get("parsed_omitted").is_none());
}

#[test]
fn exact_aggregate_parser_budget_is_separate_from_stream_budget() {
    // An oversized value leaves space for one exact fit; all three streams still fit.
    let args = r#"{"max_concurrency":1,"tasks":[{"id":"too-big","command":"echo much-longer","output":{"parse":"lines"}},{"id":"first","command":"echo x","output":{"parse":"lines"}},{"id":"over","command":"echo y","output":{"parse":"lines"}}]}"#;
    let limit = r#"{"count":1,"lines":["x"]}"#.len().to_string();
    for tool in ["sharky_parallel", "sharky_workflow"] {
        let res = calls(&[(tool, args)], &["--max-parallel-output-bytes", &limit]);
        let group = &res[0];
        let big = task(group, "too-big");
        assert!(big.get("parsed").is_none());
        assert_eq!(
            big.get("parsed_omitted").and_then(Value::as_str),
            Some("group_byte_limit")
        );
        let a = task(group, "first");
        let b = task(group, "over");
        assert_eq!(
            a.get("parsed").unwrap().encode().len(),
            limit.parse().unwrap()
        );
        assert!(a.get("parsed_omitted").is_none());
        assert!(b.get("parsed").is_none());
        assert_eq!(
            b.get("parsed_omitted").and_then(Value::as_str),
            Some("group_byte_limit")
        );
        assert_eq!(b.get("status"), Some(&Value::Int(0)));
        assert_eq!(b.get("stdout").and_then(Value::as_str), Some("y\n"));
        assert!(b.get("capture_id").is_some());
        assert_eq!(group.get("output_truncated"), Some(&Value::Bool(false)));
    }
}
