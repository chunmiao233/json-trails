use std::io::{self, Write};

use crate::error::{DataError, Error, IoOperation, Source};
use crate::forward::{ObjectOrder, write_stream_header, write_stream_item};
use crate::io::{Input, Output};
use crate::json::{JsonError, parse_document_with_depth};
use crate::text::BytePosition;

pub const MAX_STREAM_RECORD_BYTES: u64 = 8_388_608;
const RECORD_LIMIT_BYTES: usize = 8_388_608;

const REC_R: &str = "streaming record exceeds maximum size";
const REC_H: &str = "keep each record and its surrounding whitespace at or below 8388608 bytes";
const IDX_R: &str = "streaming array index exceeds supported range";
const IDX_H: &str = "limit the stream to at most 4294967296 elements";
const OPEN_R: &str = "expected '[' to start a top-level JSON array";
const OPEN_H: &str =
    "provide one top-level JSON array, or use --stream for newline-delimited values";
const AFTER_R: &str = "expected a JSON value after ','";
const AFTER_H: &str = "provide a value after the comma or close the array";
const EOF_R: &str = "unterminated top-level JSON array; expected ']'";
const EOF_H: &str = "close the top-level array with ']'";
const SEP_R: &str = "expected ',' or ']' after array element";
const SEP_H: &str = "separate array elements with ',' and close the array with ']'";
const GAP_R: &str = "missing array element before ','";
const GAP_H: &str = "provide a JSON value between commas, or remove the extra comma";
const TRAIL_R: &str = "trailing comma before ']' in top-level array";
const TRAIL_H: &str = "remove the comma after the last array element";
const TAIL_R: &str = "trailing content after top-level JSON array";
const TAIL_H: &str = "remove all non-whitespace content after the closing ']'";

type Check = Result<(), Error>;

fn plain(s: &Source, p: BytePosition, r: &str, h: &str) -> DataError {
    DataError::new(s.clone(), p.line, p.column, r, h)
}

fn limited(s: &Source, p: BytePosition, r: &str, lim: u64, u: &'static str, h: &str) -> DataError {
    DataError::limit(s.clone(), p.line, p.column, r, lim, u, h)
}

fn data_error(s: &Source, p: BytePosition, rec: Option<u64>, r: &str, h: &str) -> Error {
    let mut error = plain(s, p, r, h);
    if let Some(rec) = rec {
        error = error.with_record(rec);
    }
    error.into()
}

fn limit_position(line: u64) -> BytePosition {
    BytePosition {
        line,
        column: MAX_STREAM_RECORD_BYTES + 1,
    }
}

fn record_limit_error(s: &Source, p: BytePosition, rec: u64) -> Error {
    limited(s, p, REC_R, MAX_STREAM_RECORD_BYTES, "bytes", REC_H)
        .with_record(rec)
        .into()
}

fn index_limit_error(s: &Source, p: BytePosition, rec: u64) -> Error {
    limited(s, p, IDX_R, u64::from(u32::MAX), "maximum index", IDX_H)
        .with_record(rec)
        .into()
}

fn line_limit_error(s: &Source, line: u64, rec: u64) -> Error {
    record_limit_error(s, limit_position(line), rec.saturating_add(1))
}

fn json_record_error(s: &Source, at: BytePosition, buf: &[u8], err: JsonError, rec: u64) -> Error {
    let pos = at.at_offset(buf, err.offset);
    let data = match err.limit_threshold {
        Some(lim) => limited(s, pos, err.reason, lim, "containers", err.hint),
        None => plain(s, pos, err.reason, err.hint),
    };
    data.with_record(rec).into()
}

struct RecordWriter<'a> {
    source: &'a Source,
    output: &'a mut Output,
    order: ObjectOrder,
    colored: bool,
}
impl RecordWriter<'_> {
    fn emit(&mut self, bytes: &[u8], start: BytePosition, record_no: u64) -> Check {
        let value = parse_document_with_depth(bytes, 1)
            .map_err(|error| json_record_error(self.source, start, bytes, error, record_no))?;
        let index_value = record_no.saturating_sub(1);
        let index = u32::try_from(index_value)
            .map_err(|_| index_limit_error(self.source, start, record_no))?;
        let (order, colored) = (self.order, self.colored);
        write_and_flush(self.output, |w| {
            write_stream_item(w, index, &value, order, colored)
        })
    }
}

struct OutputBridge<'a> {
    output: &'a mut Output,
    failure: Option<Error>,
}
impl OutputBridge<'_> {
    fn capture<T>(&mut self, result: Result<T, Error>, message: &'static str) -> io::Result<T> {
        result.map_err(|error| {
            self.failure = Some(error);
            io::Error::other(message)
        })
    }
}
impl Write for OutputBridge<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let result = self.output.write_all(buffer);
        self.capture(result, "output write failed")?;
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let result = self.output.flush();
        self.capture(result, "output flush failed")
    }
}

fn write_and_flush(
    output: &mut Output,
    write: impl FnOnce(&mut OutputBridge<'_>) -> io::Result<()>,
) -> Check {
    let (result, failure) = {
        let mut bridge = OutputBridge {
            output,
            failure: None,
        };
        let result = write(&mut bridge);
        (result, bridge.failure.take())
    };
    if let Some(error) = failure {
        return Err(error);
    }
    result.map_err(|cause| Error::from_io(Source::Stdout, IoOperation::Write, cause))?;
    output.flush()
}

fn is_json_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}

fn update_value_state(byte: u8, depth: &mut u32, quoted: &mut bool, escaped: &mut bool) {
    if *quoted {
        if *escaped {
            *escaped = false;
        } else if byte == b'\\' {
            *escaped = true;
        } else if byte == b'"' {
            *quoted = false;
        }
        return;
    }
    match byte {
        b'"' => *quoted = true,
        b'[' | b'{' => *depth = depth.saturating_add(1),
        b']' | b'}' => *depth = depth.saturating_sub(1),
        _ => {}
    }
}

pub fn run_line_stream(
    input: &mut Input,
    output: &mut Output,
    order: ObjectOrder,
    colored: bool,
) -> Check {
    let source = input.source().clone();
    write_and_flush(output, |w| write_stream_header(w, colored))?;
    let mut writer = RecordWriter {
        source: &source,
        output,
        order,
        colored,
    };
    let mut record = Vec::new();
    let mut line_no = 1_u64;
    let mut record_no = 0_u64;
    loop {
        let mut terminated = false;
        loop {
            let available = input.fill_buf()?;
            if available.is_empty() {
                break;
            }
            if let Some(index) = available.iter().position(|&byte| byte == b'\n') {
                let raw_len = record.len().saturating_add(index);
                let final_is_cr = if index > 0 {
                    available[index - 1] == b'\r'
                } else {
                    record.last().copied() == Some(b'\r')
                };
                let effective_len = if final_is_cr {
                    raw_len.saturating_sub(1)
                } else {
                    raw_len
                };
                if effective_len > RECORD_LIMIT_BYTES {
                    return Err(line_limit_error(&source, line_no, record_no));
                }
                record.extend_from_slice(&available[..index]);
                if final_is_cr {
                    record.pop();
                }
                input.consume(index + 1);
                line_no = line_no.saturating_add(1);
                terminated = true;
                break;
            }
            let chunk_len = available.len();
            let new_len = record.len().saturating_add(chunk_len);
            let pending_limit = RECORD_LIMIT_BYTES + 1;
            let non_cr_pending =
                new_len == pending_limit && available.last().copied() != Some(b'\r');
            if new_len > pending_limit || non_cr_pending {
                return Err(line_limit_error(&source, line_no, record_no));
            }
            record.extend_from_slice(available);
            input.consume(chunk_len);
        }
        if terminated {
            record_no = record_no.saturating_add(1);
            let start = BytePosition {
                line: line_no.saturating_sub(1),
                column: 1,
            };
            writer.emit(&record, start, record_no)?;
            record.clear();
            continue;
        }
        if record.is_empty() {
            break;
        }
        if record.len() > RECORD_LIMIT_BYTES {
            return Err(line_limit_error(&source, line_no, record_no));
        }
        record_no = record_no.saturating_add(1);
        let start = BytePosition {
            line: line_no,
            column: 1,
        };
        writer.emit(&record, start, record_no)?;
        record.clear();
        break;
    }
    Ok(())
}

fn confirm_array_open(inp: &mut Input, cur: &mut BytePosition, src: &Source) -> Check {
    loop {
        let mut used = 0;
        let mut found = false;
        {
            let available = inp.fill_buf()?;
            if available.is_empty() {
                return Err(data_error(src, *cur, None, OPEN_R, OPEN_H));
            }
            while used < available.len() {
                let byte = available[used];
                if is_json_whitespace(byte) {
                    used += 1;
                } else if byte == b'[' {
                    used += 1;
                    found = true;
                    break;
                } else {
                    let pos = cur.at_offset(available, used);
                    return Err(data_error(src, pos, None, OPEN_R, OPEN_H));
                }
            }
            *cur = cur.at_offset(available, used);
        }
        inp.consume(used);
        if found {
            return Ok(());
        }
    }
}

pub fn run_array_stream(
    input: &mut Input,
    output: &mut Output,
    order: ObjectOrder,
    colored: bool,
) -> Check {
    let source = input.source().clone();
    let mut cursor = BytePosition::start();
    confirm_array_open(input, &mut cursor, &source)?;
    write_and_flush(output, |w| write_stream_header(w, colored))?;
    let mut writer = RecordWriter {
        source: &source,
        output,
        order,
        colored,
    };
    let mut record = Vec::new();
    let mut record_len = 0_u64;
    let mut first_over = None;
    let mut started = false;
    let mut start = cursor;
    let mut depth = 0_u32;
    let mut in_string = false;
    let mut escaped = false;
    let mut after_comma = false;
    let mut completed = 0_u64;
    let mut closed = false;
    while !closed {
        let mut used = 0_usize;
        let mut delimiter = None;
        {
            let available = input.fill_buf()?;
            let empty = available.is_empty();
            if empty {
                let rec_no = completed.saturating_add(1);
                if !started {
                    let (r, h, rec) = if after_comma {
                        (AFTER_R, AFTER_H, Some(rec_no))
                    } else {
                        (EOF_R, EOF_H, None)
                    };
                    return Err(data_error(&source, cursor, rec, r, h));
                }
                return match parse_document_with_depth(&record, 1) {
                    Ok(_) => Err(data_error(&source, cursor, Some(rec_no), SEP_R, SEP_H)),
                    Err(error) => Err(json_record_error(&source, start, &record, error, rec_no)),
                };
            }
            if !empty {
                let mut known_at = 0_usize;
                let mut known_pos = cursor;
                let mut position = |offset: usize| {
                    if offset > known_at {
                        let width = offset - known_at;
                        known_pos = known_pos.at_offset(&available[known_at..offset], width);
                        known_at = offset;
                    }
                    known_pos
                };
                while used < available.len() {
                    let byte = available[used];
                    if !started {
                        if is_json_whitespace(byte) {
                            record_len = record_len.saturating_add(1);
                            if first_over.is_none() && record_len > MAX_STREAM_RECORD_BYTES {
                                first_over = Some(position(used));
                            }
                            used += 1;
                            continue;
                        }
                        if byte == b',' {
                            return Err(data_error(
                                &source,
                                position(used),
                                Some(completed.saturating_add(1)),
                                GAP_R,
                                GAP_H,
                            ));
                        }
                        if byte == b']' {
                            if after_comma {
                                return Err(data_error(
                                    &source,
                                    position(used),
                                    Some(completed.saturating_add(1)),
                                    TRAIL_R,
                                    TRAIL_H,
                                ));
                            }
                            used += 1;
                            closed = true;
                            break;
                        }
                        let pos = position(used);
                        started = true;
                        after_comma = false;
                        start = pos;
                        record_len = record_len.saturating_add(1);
                        if first_over.is_none() && record_len > MAX_STREAM_RECORD_BYTES {
                            first_over = Some(pos);
                        }
                        if record_len > MAX_STREAM_RECORD_BYTES {
                            let at = first_over.unwrap_or(pos);
                            return Err(record_limit_error(
                                &source,
                                at,
                                completed.saturating_add(1),
                            ));
                        }
                        record.push(byte);
                        update_value_state(byte, &mut depth, &mut in_string, &mut escaped);
                        used += 1;
                        continue;
                    }
                    if !in_string && depth == 0 && matches!(byte, b',' | b']') {
                        used += 1;
                        delimiter = Some(byte == b']');
                        break;
                    }
                    if record_len.saturating_add(1) > MAX_STREAM_RECORD_BYTES {
                        return Err(record_limit_error(
                            &source,
                            position(used),
                            completed.saturating_add(1),
                        ));
                    }
                    record_len = record_len.saturating_add(1);
                    record.push(byte);
                    update_value_state(byte, &mut depth, &mut in_string, &mut escaped);
                    used += 1;
                }
                cursor = position(used);
            }
        }
        input.consume(used);
        if let Some(closing) = delimiter {
            let rec_no = completed.saturating_add(1);
            writer.emit(&record, start, rec_no)?;
            completed = completed.saturating_add(1);
            record.clear();
            record_len = 0;
            first_over = None;
            started = false;
            depth = 0;
            in_string = false;
            escaped = false;
            closed = closing;
            after_comma = !closing;
        }
    }
    consume_tail(input, &mut cursor, &source)
}

fn consume_tail(inp: &mut Input, cur: &mut BytePosition, src: &Source) -> Check {
    loop {
        let mut used = 0;
        {
            let available = inp.fill_buf()?;
            if available.is_empty() {
                return Ok(());
            }
            while used < available.len() {
                if !is_json_whitespace(available[used]) {
                    let pos = cur.at_offset(available, used);
                    return Err(data_error(src, pos, None, TAIL_R, TAIL_H));
                }
                used += 1;
            }
            *cur = cur.at_offset(available, used);
        }
        inp.consume(used);
    }
}
