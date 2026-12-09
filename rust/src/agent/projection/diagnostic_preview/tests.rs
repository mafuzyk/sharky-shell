use super::*;
use crate::agent::json::StreamData;
use crate::agent::projection::project_stream;
use crate::agent::protocol::OutputSpec;

fn excerpt(p: Preview) -> String {
    match p.selection {
        Selection::Excerpt(text) => text,
        other => panic!("expected excerpt, got {other:?}"),
    }
}

#[test]
fn finds_buried_error_head_tail_misses_at_the_same_budget() {
    let log: String = (1..=404)
        .map(|i| match i {
            181 => "error[E0425]: cannot find value `paint` in this scope\n".into(),
            182 => "  --> src/panel.rs:12:5\n".into(),
            183 => "   |\n".into(),
            184 => "12 |     paint();\n".into(),
            185 => "   |     ^^^^^\n".into(),
            404 => "error: could not compile `ui` due to 1 previous error\n".into(),
            _ => format!("    Checking fixture-{i}\n"),
        })
        .collect();
    const BUDGET: usize = 256;
    let ht = OutputSpec {
        strip_ansi: false,
        grep: None,
        context: 0,
        head_lines: Some(3),
        tail_lines: Some(3),
        max_bytes: Some(BUDGET),
        parse: None,
    };
    let mut remaining = BUDGET;
    let (head_tail, _) = project_stream(
        log.as_bytes(),
        log.len() as u64,
        &ht,
        BUDGET,
        &mut remaining,
        &mut false,
    );
    let StreamData::Utf8(head_tail) = head_tail.data else {
        panic!("expected text")
    };
    assert!(!head_tail.contains("E0425"));
    let body = excerpt(preview(
        CaptureStream::Stderr,
        log.as_bytes(),
        log.len() as u64,
        BUDGET,
    ));
    assert!(body.contains("stderr:L181 error[E0425]: cannot find value"));
    assert!(body.contains("stderr:L182   --> src/panel.rs:12:5"));
    assert!(body.contains("stderr:L184 12 |     paint();"));
    assert!(body.contains("stderr:L185    |     ^^^^^"));
    assert!(!body.contains("fixture-"));
    assert!(body.len() <= BUDGET);
    eprintln!(
        "fixture=404 lines; budget={BUDGET}; head_tail={} B; diagnostic={} B",
        head_tail.len(),
        body.len()
    );
}

#[test]
fn recognizes_a_colored_pytest_summary_and_preserves_original_line_numbers() {
    let raw =
        "setup\r\n\n\x1b[31mFAILED tests/test_ui.py::test_title - AssertionError: café\x1b[0m\r\n";
    let body = excerpt(preview(
        CaptureStream::Stdout,
        raw.as_bytes(),
        raw.len() as u64,
        128,
    ));
    assert_eq!(
        body,
        "stdout:L3 FAILED tests/test_ui.py::test_title - AssertionError: café"
    );
}

#[test]
fn retains_byte_budget_even_for_a_very_long_multibyte_headline() {
    let raw = format!("error[E0425]: {}\n  --> src/lib.rs:1:1\n", "é".repeat(8192));
    for budget in 0..140 {
        match preview(
            CaptureStream::Stderr,
            raw.as_bytes(),
            raw.len() as u64,
            budget,
        )
        .selection
        {
            Selection::TooSmall => assert!(budget < 40),
            Selection::Excerpt(body) => {
                assert!(body.starts_with("stderr:L1 error[E0425]"));
                assert!(body.len() <= budget);
            }
            other => panic!("unexpected result {other:?}"),
        }
    }
    let enough = excerpt(preview(
        CaptureStream::Stderr,
        raw.as_bytes(),
        raw.len() as u64,
        128,
    ));
    assert!(enough.contains("…"));
    assert!(enough.contains("stderr:L2   --> src/lib.rs:1:1"));
}

#[test]
fn reports_limited_coverage_without_claiming_an_error_in_unknown_or_success_output() {
    for raw in [
        b"not a recognized diagnostic\n".as_slice(),
        b"build succeeded\n",
        b"0 errors\n",
        b"FAILED to open optional preview\n",
    ] {
        for (extra, prefix) in [(0, false), (1000, true)] {
            assert_eq!(
                preview(CaptureStream::Stderr, raw, raw.len() as u64 + extra, 128),
                Preview {
                    retained_prefix: prefix,
                    selection: Selection::NoMatch
                }
            );
        }
    }
    assert_eq!(
        preview(CaptureStream::Stderr, b"error[E0425]: hi\n\xff", 20, 128).selection,
        Selection::NonText
    );
    let raw = b"error[E0425]: hi\n\xc3"; // partial UTF-8 at the end of a retained prefix
    let partial = preview(CaptureStream::Stderr, raw, raw.len() as u64 + 1, 128);
    assert!(partial.retained_prefix);
    assert_eq!(excerpt(partial), "stderr:L1 error[E0425]: hi");
}

#[test]
fn picks_one_diagnostic_and_does_not_add_unrelated_or_duplicate_lines() {
    let raw = "error: could not compile `foo`\nerror[E0425]: café\n  --> s.rs:4:1\nunrelated\nerror[E0425]: café\n";
    let body = excerpt(preview(
        CaptureStream::Stdout,
        raw.as_bytes(),
        raw.len() as u64,
        256,
    ));
    assert_eq!(
        body,
        "stdout:L2 error[E0425]: café\nstdout:L3   --> s.rs:4:1"
    );
}

#[test]
fn reads_an_uncoded_rustc_diagnostic_only_when_an_arrow_follows() {
    let raw = "error: unexpected token\n --> here.rs:7:1";
    let body = excerpt(preview(
        CaptureStream::Stderr,
        raw.as_bytes(),
        raw.len() as u64,
        256,
    ));
    assert_eq!(
        body,
        "stderr:L1 error: unexpected token\nstderr:L2  --> here.rs:7:1"
    );
}

#[test]
fn declines_nontext_and_multiline_controls_and_ignores_incomplete_last_line() {
    for bytes in [
        b"error[E0425]: hidden\0more".as_slice(),
        b"error[E0425]: hidden\xff",
    ] {
        assert_eq!(
            preview(CaptureStream::Stderr, bytes, bytes.len() as u64, 64).selection,
            Selection::NonText
        );
    }
    for bytes in [
        b"\x1b]title\nerror[E0425]: not output\x07\n".as_slice(),
        b"\x1bP\nerror[E0425]: not output\x1b\\\n",
    ] {
        assert_eq!(
            preview(CaptureStream::Stderr, bytes, bytes.len() as u64, 64).selection,
            Selection::NoMatch
        );
    }
    let raw = b"progress\nerror[E0425]: clipped";
    assert_eq!(
        preview(CaptureStream::Stderr, raw, raw.len() as u64 + 1, 64),
        Preview {
            retained_prefix: true,
            selection: Selection::NoMatch
        }
    );
}
