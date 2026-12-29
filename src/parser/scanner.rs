//! Locates part bodies between the two container markers.
//!
//! The container is line oriented. Markers must sit alone on a line, but the
//! scanner tolerates surrounding spaces and both LF and CRLF endings. Text that
//! sits outside a marker pair is discarded, which is what real-world captures
//! expect: a damaged part must not leak into the next one.

use crate::parser::error::RifError;
use crate::parser::limits::{Cancel, CaptureLimits};

/// Opens a part body.
pub const OPEN_MARKER: &[u8] = b"--BEGIN ROUTEROS SUPOUT SECTION";

/// Closes a part body.
pub const CLOSE_MARKER: &[u8] = b"--END ROUTEROS SUPOUT SECTION";

/// Cancellation checkpoint granularity, in scanned input bytes.
///
/// The scan checks the token once per input line and additionally every
/// [`CANCEL_CHECK_BYTES`] of scanned bytes (on top of the per-line check), so
/// a capture made of a few very long lines still observes cancellation
/// promptly instead of only at the next line boundary. This mirrors the
/// worker's chunk-based `CANCEL_CHECK_EVERY` pacing: both trade a cheap
/// periodic atomic load for bounded cancellation latency.
const CANCEL_CHECK_BYTES: usize = 1024 * 1024;

/// Maximum structural notes retained per scan.
///
/// A hostile file could otherwise pile up one note per line and exhaust
/// memory through the notes vector alone. Oddities past this cap are counted
/// but dropped.
const MAX_NOTES: usize = 1000;

/// Record a structural oddity, keeping at most [`MAX_NOTES`] entries.
///
/// `seen` counts every oddity — including the dropped ones — independently of
/// how many entries the caller pre-loaded into `notes`, so the cap stays exact
/// even for a reused buffer.
#[inline]
fn push_note(notes: &mut Vec<ContainerNote>, seen: &mut usize, note: ContainerNote) {
    *seen += 1;
    if notes.len() < MAX_NOTES {
        notes.push(note);
    }
}

/// Byte range of one part body inside the capture buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartSpan {
    /// First byte of the body.
    pub start: usize,
    /// One past the last byte of the body.
    pub end: usize,
}

/// Result of one container scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanReport {
    /// Every part body, in file order.
    pub spans: Vec<PartSpan>,
    /// Total oddities seen, including those dropped after [`MAX_NOTES`].
    pub notes_total: usize,
}

/// A structural oddity that did not abort the read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ContainerNote {
    /// A new part opened before the previous one closed; the previous was dropped.
    NestedOpen {
        /// Byte offset of the second opening marker.
        offset: usize,
    },
    /// A closing marker appeared outside any part.
    StrayClose {
        /// Byte offset of the stray marker.
        offset: usize,
    },
    /// Non-whitespace bytes followed the last part.
    TrailingText {
        /// Byte offset at which the trailing bytes start.
        offset: usize,
    },
}

/// Trim ASCII whitespace from both ends of a byte slice.
#[inline]
fn trim_ascii(mut line: &[u8]) -> &[u8] {
    while let Some((&first, rest)) = line.split_first() {
        if first.is_ascii_whitespace() {
            line = rest;
        } else {
            break;
        }
    }
    while let Some((&last, rest)) = line.split_last() {
        if last.is_ascii_whitespace() {
            line = rest;
        } else {
            break;
        }
    }
    line
}

/// Tracks scanned bytes so cancellation is polled at every
/// [`CANCEL_CHECK_BYTES`] of input, including inside a single long line.
struct ScanCancellation<'a> {
    cancel: &'a Cancel,
    scanned: usize,
    next_check: usize,
}

impl<'a> ScanCancellation<'a> {
    fn new(cancel: &'a Cancel) -> Self {
        Self {
            cancel,
            scanned: 0,
            next_check: CANCEL_CHECK_BYTES,
        }
    }

    /// Account for `bytes` more scanned input, checking the token at every
    /// crossed checkpoint.
    fn advance(&mut self, bytes: usize) -> Result<(), RifError> {
        self.scanned = self.scanned.saturating_add(bytes);
        while self.scanned >= self.next_check {
            self.next_check = self.next_check.saturating_add(CANCEL_CHECK_BYTES);
            if self.cancel.is_cancelled() {
                return Err(RifError::Cancelled);
            }
        }
        Ok(())
    }
}

/// Return the line starting at `cursor` and the offset of its terminating `\n`.
///
/// The returned line never includes the newline or a trailing carriage return.
/// Only bytes up to the largest valid line envelope are inspected: when no
/// newline appears within `max_line_bytes` plus an optional `\r` and `\n`, the
/// line is rejected as [`RifError::LineTooLong`] without walking the rest of
/// the input. Scanning proceeds in [`CANCEL_CHECK_BYTES`] chunks through
/// `scanned`, so cancellation is observed inside a single long line too.
fn read_line<'a>(
    source: &'a [u8],
    cursor: usize,
    max_line_bytes: usize,
    scanned: &mut ScanCancellation<'_>,
) -> Result<(&'a [u8], usize), RifError> {
    // A valid line holds at most `max_line_bytes` content plus an optional
    // trailing `\r` and the `\n` terminator.
    let envelope_end = cursor
        .saturating_add(max_line_bytes)
        .saturating_add(2)
        .min(source.len());
    let mut position = cursor;
    let mut newline = None;
    while position < envelope_end {
        let chunk_end = position
            .saturating_add(CANCEL_CHECK_BYTES)
            .min(envelope_end);
        if let Some(offset) = source[position..chunk_end]
            .iter()
            .position(|&byte| byte == b'\n')
        {
            let newline_offset = position + offset;
            scanned.advance(newline_offset - position + 1)?;
            newline = Some(newline_offset);
            break;
        }
        scanned.advance(chunk_end - position)?;
        position = chunk_end;
    }
    let (mut line, end) = match newline {
        Some(end) => (&source[cursor..end], end),
        // No newline inside the full valid envelope: the line is over budget,
        // so fail without reading its remaining possibly huge tail.
        None if envelope_end < source.len() => {
            return Err(RifError::LineTooLong {
                offset: cursor,
                limit: max_line_bytes,
            });
        }
        None => (&source[cursor..source.len()], source.len()),
    };
    if line.last() == Some(&b'\r') {
        line = &line[..line.len() - 1];
    }
    if line.len() > max_line_bytes {
        return Err(RifError::LineTooLong {
            offset: cursor,
            limit: max_line_bytes,
        });
    }
    Ok((line, end))
}

/// Walk the container and record every part body.
///
/// Structural problems become entries in `notes`; the read only fails when a
/// limit is exceeded or when strict marker handling is requested.
///
/// This is the non-cancellable convenience wrapper around
/// [`locate_parts_cancellable`]; it uses a never-cancelled token.
///
/// # Errors
///
/// Returns [`RifError::UnterminatedPart`] when the last part is never closed,
/// [`RifError::LineTooLong`] when a line exceeds its budget, and the marker
/// errors when [`CaptureLimits::strict_markers`] is set.
pub fn locate_parts(
    source: &[u8],
    limits: &CaptureLimits,
    notes: &mut Vec<ContainerNote>,
) -> Result<Vec<PartSpan>, RifError> {
    locate_parts_cancellable(source, limits, notes, &Cancel::default())
}

/// Walk the container and record every part body, honouring a cancellation
/// token.
///
/// The token is checked once per input line and additionally every
/// [`CANCEL_CHECK_BYTES`] of scanned bytes, so a scan of a very large capture
/// can be abandoned between lines — or between megabyte checkpoints within a
/// single long line. Cancellation aborts with [`RifError::Cancelled`] rather
/// than producing a partial span list.
///
/// # Errors
///
/// Everything [`locate_parts`] reports, plus [`RifError::Cancelled`] when the
/// token is raised.
pub fn locate_parts_cancellable(
    source: &[u8],
    limits: &CaptureLimits,
    notes: &mut Vec<ContainerNote>,
    cancel: &Cancel,
) -> Result<Vec<PartSpan>, RifError> {
    Ok(scan_cancellable(source, limits, notes, cancel)?.spans)
}

/// Walk the container and report every part body plus the total oddity count.
///
/// This is [`locate_parts_cancellable`] with the count that the capped
/// [`ContainerNote`] list cannot carry: the scanner keeps at most [`MAX_NOTES`]
/// entries, but a hostile or badly damaged file can produce far more. The
/// caller (the viewer) surfaces the real count instead of reporting the cap as
/// if it were the total.
///
/// # Errors
///
/// Everything [`locate_parts`] reports, plus [`RifError::Cancelled`].
pub fn scan_cancellable(
    source: &[u8],
    limits: &CaptureLimits,
    notes: &mut Vec<ContainerNote>,
    cancel: &Cancel,
) -> Result<ScanReport, RifError> {
    let mut spans = Vec::new();
    let mut cursor = 0usize;
    let mut open: Option<usize> = None;
    let mut last_close_line_end: Option<usize> = None;
    let mut notes_seen = 0usize;
    let mut cancellation = ScanCancellation::new(cancel);
    // `notes` may be reused across calls; only entries appended from here on
    // were produced (and counted) by this scan.
    let notes_at_start = notes.len();

    while cursor < source.len() {
        if cancel.is_cancelled() {
            return Err(RifError::Cancelled);
        }
        let (line, line_end) = read_line(source, cursor, limits.max_line_bytes, &mut cancellation)?;

        let content = trim_ascii(line);
        if content == OPEN_MARKER {
            if open.is_some() {
                push_note(
                    notes,
                    &mut notes_seen,
                    ContainerNote::NestedOpen { offset: cursor },
                );
                if limits.strict_markers {
                    return Err(RifError::NestedOpen { offset: cursor });
                }
            }
            open = Some((line_end + 1).min(source.len()));
        } else if content == CLOSE_MARKER {
            if let Some(start) = open.take() {
                spans.push(PartSpan { start, end: cursor });
                if spans.len() > limits.max_parts {
                    return Err(RifError::TooManyParts {
                        found: spans.len(),
                        limit: limits.max_parts,
                    });
                }
            } else {
                push_note(
                    notes,
                    &mut notes_seen,
                    ContainerNote::StrayClose { offset: cursor },
                );
                if limits.strict_markers {
                    return Err(RifError::StrayClose { offset: cursor });
                }
            }
            last_close_line_end = Some(line_end);
        }

        if line_end >= source.len() {
            break;
        }
        cursor = line_end + 1;
    }

    if let Some(start) = open {
        return Err(RifError::UnterminatedPart { offset: start });
    }

    if let Some(tail) = last_close_line_end {
        let rest = &source[(tail + 1).min(source.len())..];
        if let Some(offset) = rest.iter().position(|byte| !byte.is_ascii_whitespace()) {
            push_note(
                notes,
                &mut notes_seen,
                ContainerNote::TrailingText {
                    offset: tail + 1 + offset,
                },
            );
        }
    }

    debug_assert!(
        notes_seen >= notes.len().saturating_sub(notes_at_start),
        "every note stored by this scan was counted when seen"
    );
    Ok(ScanReport {
        spans,
        notes_total: notes_seen,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(parts: &[&str]) -> Vec<u8> {
        let mut source = Vec::new();
        for part in parts {
            source.extend_from_slice(OPEN_MARKER);
            source.push(b'\n');
            source.extend_from_slice(part.as_bytes());
            source.push(b'\n');
            source.extend_from_slice(CLOSE_MARKER);
            source.push(b'\n');
        }
        source
    }

    #[test]
    fn finds_every_body_and_excludes_the_markers() {
        let source = body(&["AAAA", "BBBB"]);
        let mut notes = Vec::new();
        let spans = locate_parts(&source, &CaptureLimits::default(), &mut notes).unwrap();
        assert_eq!(spans.len(), 2);
        assert!(notes.is_empty(), "unexpected notes: {notes:?}");
        // The body range keeps the line ending; the transcoder skips whitespace.
        assert_eq!(&source[spans[0].start..spans[0].end], b"AAAA\n");
        assert_eq!(&source[spans[1].start..spans[1].end], b"BBBB\n");
    }

    #[test]
    fn crlf_and_leading_spaces_are_tolerated() {
        let source =
            b"  --BEGIN ROUTEROS SUPOUT SECTION \r\nAA\r\n--END ROUTEROS SUPOUT SECTION\r\n";
        let mut notes = Vec::new();
        let spans = locate_parts(source, &CaptureLimits::default(), &mut notes).unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(&source[spans[0].start..spans[0].end], b"AA\r\n");
    }

    #[test]
    fn outer_text_is_discarded() {
        let mut source = b"junk before\n".to_vec();
        source.extend_from_slice(&body(&["AAAA"]));
        source.extend_from_slice(b"junk after\n");
        let mut notes = Vec::new();
        let spans = locate_parts(&source, &CaptureLimits::default(), &mut notes).unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(
            notes,
            vec![ContainerNote::TrailingText {
                offset: source.len() - 11
            }]
        );
    }

    #[test]
    fn nested_open_is_noted_and_the_previous_part_is_dropped() {
        let mut source = Vec::new();
        source.extend_from_slice(OPEN_MARKER);
        source.push(b'\n');
        source.extend_from_slice(b"AAAA\n");
        source.extend_from_slice(OPEN_MARKER);
        source.push(b'\n');
        source.extend_from_slice(b"BBBB\n");
        source.extend_from_slice(CLOSE_MARKER);
        source.push(b'\n');
        let mut notes = Vec::new();
        let spans = locate_parts(&source, &CaptureLimits::default(), &mut notes).unwrap();
        assert_eq!(spans.len(), 1);
        assert!(matches!(
            notes.as_slice(),
            [ContainerNote::NestedOpen { .. }]
        ));
    }

    #[test]
    fn stray_close_is_noted() {
        let mut source = b"AAAA\n".to_vec();
        source.extend_from_slice(CLOSE_MARKER);
        source.push(b'\n');
        let mut notes = Vec::new();
        let spans = locate_parts(&source, &CaptureLimits::default(), &mut notes).unwrap();
        assert!(spans.is_empty(), "unexpected spans: {spans:?}");
        assert_eq!(notes, vec![ContainerNote::StrayClose { offset: 5 }]);
    }

    #[test]
    fn unterminated_part_is_an_error() {
        let mut source = Vec::new();
        source.extend_from_slice(OPEN_MARKER);
        source.push(b'\n');
        source.extend_from_slice(b"AAAA\n");
        let error = locate_parts(&source, &CaptureLimits::default(), &mut Vec::new())
            .expect_err("open part must be reported");
        assert!(matches!(error, RifError::UnterminatedPart { .. }));
    }

    #[test]
    fn part_count_budget_aborts_the_scan_early() {
        let source = body(&["AAAA", "BBBB", "CCCC"]);
        let limits = CaptureLimits {
            max_parts: 2,
            ..CaptureLimits::default()
        };
        let error = locate_parts(&source, &limits, &mut Vec::new()).expect_err("budget must trip");
        assert!(matches!(
            error,
            RifError::TooManyParts { found: 3, limit: 2 }
        ));
    }

    #[test]
    fn notes_are_capped_while_scanning_continues() {
        let mut source = Vec::new();
        for _ in 0..1500 {
            source.extend_from_slice(CLOSE_MARKER);
            source.push(b'\n');
        }
        let mut notes = Vec::new();
        let spans = locate_parts(&source, &CaptureLimits::default(), &mut notes)
            .expect("stray closes must not abort");
        assert!(spans.is_empty(), "unexpected spans: {spans:?}");
        assert_eq!(notes.len(), 1000, "notes must stop growing at the cap");
        assert!(
            notes
                .iter()
                .all(|note| matches!(note, ContainerNote::StrayClose { .. }))
        );
    }

    #[test]
    fn scan_report_counts_notes_beyond_the_cap() {
        let mut source = Vec::new();
        for _ in 0..1500 {
            source.extend_from_slice(CLOSE_MARKER);
            source.push(b'\n');
        }
        let mut notes = Vec::new();
        let report = scan_cancellable(
            &source,
            &CaptureLimits::default(),
            &mut notes,
            &Cancel::default(),
        )
        .expect("stray closes must not abort");
        assert_eq!(report.spans.len(), 0, "stray closes produce no spans");
        assert_eq!(notes.len(), MAX_NOTES, "retained notes are capped");
        assert_eq!(
            report.notes_total, 1500,
            "the report must carry the real total"
        );
    }

    #[test]
    fn a_hundred_thousand_spans_trip_the_default_budget() {
        let one = body(&["AAAA"]);
        let mut source = Vec::with_capacity(one.len() * 100_001);
        for _ in 0..100_001 {
            source.extend_from_slice(&one);
        }
        let error = locate_parts(&source, &CaptureLimits::default(), &mut Vec::new())
            .expect_err("default part budget must trip");
        assert!(matches!(
            error,
            RifError::TooManyParts {
                found: 100_001,
                limit: 100_000
            }
        ));
    }

    #[test]
    fn cancelled_token_aborts_the_scan() {
        let source = body(&["AAAA"]);
        let cancel = Cancel::new();
        cancel.cancel();
        let error =
            locate_parts_cancellable(&source, &CaptureLimits::default(), &mut Vec::new(), &cancel)
                .expect_err("a cancelled scan must abort");
        assert!(matches!(error, RifError::Cancelled));
    }

    #[test]
    fn a_prepopulated_notes_buffer_does_not_break_the_scan() {
        // The buffer is reused and already full, so this scan stores nothing.
        // The debug assertion must compare against notes added by *this* call,
        // not the buffer length.
        let mut notes = vec![ContainerNote::StrayClose { offset: 0 }; MAX_NOTES];
        let mut source = Vec::new();
        source.extend_from_slice(CLOSE_MARKER);
        source.push(b'\n');
        let spans = locate_parts(&source, &CaptureLimits::default(), &mut notes)
            .expect("a full notes buffer must not break scanning");
        assert!(spans.is_empty(), "unexpected spans: {spans:?}");
        assert_eq!(
            notes.len(),
            MAX_NOTES,
            "the cap keeps the reused buffer stable"
        );
    }

    #[test]
    fn strict_mode_escalates_notes() {
        let mut source = b"AAAA\n".to_vec();
        source.extend_from_slice(CLOSE_MARKER);
        source.push(b'\n');
        let limits = CaptureLimits {
            strict_markers: true,
            ..CaptureLimits::default()
        };
        let error =
            locate_parts(&source, &limits, &mut Vec::new()).expect_err("strict mode must abort");
        assert!(matches!(error, RifError::StrayClose { .. }));
    }

    #[test]
    fn bounded_line_reader_accepts_the_full_envelope_and_strips_crlf() {
        let cancel = Cancel::new();
        let mut scanned = ScanCancellation::new(&cancel);
        let (line, newline) = read_line(b"abcd\r\n", 0, 4, &mut scanned).expect("valid line");
        assert_eq!(line, b"abcd");
        assert_eq!(newline, 5, "the newline offset stays absolute");

        let mut scanned = ScanCancellation::new(&cancel);
        let error = read_line(b"abcde\r\n", 0, 4, &mut scanned)
            .expect_err("one byte over the envelope must fail");
        assert!(matches!(
            error,
            RifError::LineTooLong {
                offset: 0,
                limit: 4
            }
        ));
    }

    #[test]
    fn bounded_line_reader_rejects_a_huge_line_without_reading_its_tail() {
        // The line is far longer than the valid envelope; only the envelope
        // itself is inspected, so the result is LineTooLong (not a full scan).
        let mut source = vec![b'x'; 4 * 1024 * 1024];
        source.push(b'\n');
        let cancel = Cancel::new();
        let mut scanned = ScanCancellation::new(&cancel);
        let error = read_line(&source, 0, 8, &mut scanned).expect_err("overlong line");
        assert!(matches!(
            error,
            RifError::LineTooLong {
                offset: 0,
                limit: 8
            }
        ));
    }

    #[test]
    fn bounded_line_reader_observes_cancellation_inside_a_long_line() {
        // No newline anywhere: the guard must poll at the 1 MiB checkpoint
        // while still scanning the first line, before the line (or the file)
        // ends.
        let source = vec![b'x'; CANCEL_CHECK_BYTES + 16];
        let cancel = Cancel::new();
        cancel.cancel();
        let max_line_bytes = CANCEL_CHECK_BYTES + 32;
        let mut scanned = ScanCancellation::new(&cancel);
        let error = read_line(&source, 0, max_line_bytes, &mut scanned)
            .expect_err("cancellation checkpoints must abort mid-line");
        assert!(matches!(error, RifError::Cancelled));
    }
}
