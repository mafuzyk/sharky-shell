//! Opt-in diagnostic projection for a failed foreground MCP command.
//! Inspect a single retained stream from byte zero, never a merged log.
//! Return the first recognized rustc error or pytest failure plus adjacent
//! diagnostic context; never infer process status from the preview.

use std::borrow::Cow;

use super::super::protocol::CaptureStream;
use super::{floor_char_boundary, strip_ansi};

#[derive(Debug, PartialEq)]
enum Selection {
    Excerpt(String),
    NoMatch,
    NonText,
    TooSmall,
}

#[derive(Debug, PartialEq)]
struct Preview {
    /// True when only the retained prefix was available, including on NoMatch.
    retained_prefix: bool,
    selection: Selection,
}

fn preview(stream: CaptureStream, retained: &[u8], raw_total: u64, budget: usize) -> Preview {
    let retained_prefix = (retained.len() as u64) < raw_total;
    let result = |selection| Preview {
        retained_prefix,
        selection,
    };
    let text = match std::str::from_utf8(retained) {
        Ok(text) => text,
        Err(e) if retained_prefix && e.error_len().is_none() => {
            std::str::from_utf8(&retained[..e.valid_up_to()]).expect("validated prefix")
        }
        Err(_) => return result(Selection::NonText),
    };
    if text.contains('\0') {
        return result(Selection::NonText);
    }
    // Do not recognize an unfinished line at the capture-store boundary.
    let text = if retained_prefix {
        text.rsplit_once('\n').map_or("", |(complete, _)| complete)
    } else {
        text
    };
    // CSI color is common compiler output. Skip OSC/DCS/control strings
    // conservatively: they can span physical lines and invalidate raw addresses.
    if text
        .as_bytes()
        .windows(2)
        .any(|s| matches!(s, b"\x1b]" | b"\x1bP" | b"\x1bX" | b"\x1b^" | b"\x1b_"))
    {
        return result(Selection::NoMatch);
    }
    let clean = |line: &str| {
        if line.contains('\x1b') {
            Some(strip_ansi(line))
        } else {
            None
        }
    };
    let mut lines = text
        .lines()
        .map(|l| clean(l).map_or(Cow::Borrowed(l), Cow::Owned))
        .enumerate()
        .peekable();
    while let Some((n, line)) = lines.next() {
        let headline = line.trim_start();
        let marker_len = if let Some((code, _)) = headline
            .strip_prefix("error[E")
            .and_then(|s| s.split_once("]:"))
            && code.len() == 4
            && code.bytes().all(|b| b.is_ascii_digit())
        {
            "error[E0000]:".len()
        } else if headline.starts_with("error:")
            && lines
                .peek()
                .is_some_and(|(_, s)| s.trim_start().starts_with("--> "))
        {
            "error:".len()
        } else if let Some(node) = headline
            .strip_prefix("FAILED ")
            .and_then(|s| s.split_whitespace().next())
            && node.contains("::")
        {
            "FAILED ".len()
        } else {
            continue;
        };
        let mut body = String::new();
        let min_header = line.len() - headline.len() + marker_len;
        // Reserve space for a location even if the diagnostic spans kilobytes.
        let label_len = format!("{}:L{} ", stream.as_str(), n + 1).len();
        let header_budget = if lines.peek().is_some_and(|(_, s)| is_context(s)) {
            budget.min((budget / 2).max(label_len + min_header + '…'.len_utf8()))
        } else {
            budget
        };
        if !append_line(&mut body, stream, n + 1, &line, header_budget, min_header) {
            return result(Selection::TooSmall);
        }
        for (m, context) in lines.take(4) {
            if !is_context(&context) || !append_line(&mut body, stream, m + 1, &context, budget, 1)
            {
                break;
            }
        }
        return result(Selection::Excerpt(body));
    }
    result(Selection::NoMatch)
}

/// Replace only a recognized excerpt in the already-computed fallback. Raw captures,
/// structured parser output, exit status and per-stream byte totals never change.
pub(crate) fn apply(
    result: &mut crate::agent::json::ExecResult,
    stdout: &crate::agent::store::StoredStream,
    stderr: &crate::agent::store::StoredStream,
    limit: usize,
) {
    use crate::agent::json::StreamData;
    if result.status == 0 {
        return;
    }
    for (stream, raw, captured) in [
        (CaptureStream::Stdout, stdout, &mut result.stdout),
        (CaptureStream::Stderr, stderr, &mut result.stderr),
    ] {
        let selected = preview(stream, &raw.bytes, raw.total_bytes, limit);
        if selected.retained_prefix {
            result.preview_prefix_only.push(stream.as_str().to_owned());
        }
        let Selection::Excerpt(body) = selected.selection else { continue; };
        let returned = body.lines().count();
        captured.data = StreamData::Utf8(body);
        captured.truncated = true; // annotated excerpt, not the verbatim capture
        if let Some(summary) = result.projection.as_mut() {
            match stream {
                CaptureStream::Stdout => summary.stdout_returned_lines = Some(returned),
                CaptureStream::Stderr => summary.stderr_returned_lines = Some(returned),
            }
        }
    }
}

fn is_context(s: &str) -> bool {
    let s = s.trim_start();
    s.starts_with("--> ")
        || s.starts_with('|')
        || s.split_once('|').is_some_and(|(indent, _)| {
            let number = indent.trim_end();
            !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
        })
}

// budget counts actual UTF-8 bytes, including label, ellipsis and separators.
fn append_line(
    out: &mut String,
    stream: CaptureStream,
    number: usize,
    line: &str,
    budget: usize,
    min_payload: usize,
) -> bool {
    let newline = if out.is_empty() { "" } else { "\n" };
    let label = format!("{newline}{}:L{number} ", stream.as_str());
    let room = budget.saturating_sub(out.len()).saturating_sub(label.len());
    let (visible, suffix) = if line.len() <= room {
        (line, "")
    } else {
        let end = floor_char_boundary(line, room.saturating_sub('…'.len_utf8()));
        if end < min_payload {
            return false;
        }
        (&line[..end], "…")
    };
    out.push_str(&label);
    out.push_str(visible);
    out.push_str(suffix);
    true
}

#[cfg(test)]
mod tests;
