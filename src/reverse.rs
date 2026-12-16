use crate::error::Error;
use crate::io::{Input, Output, OutputAdapter};
use crate::merge::MergeTree;
use crate::statement::parse_statement;

type Result<T> = std::result::Result<T, Error>;

pub fn run(input: &mut Input, output: &mut Output, compact: bool) -> Result<()> {
    let mut tree = MergeTree::new();
    let mut line = Vec::new();
    let mut line_number = 1_u64;
    let mut eof_line = 1_u64;
    let mut eof_column = 1_u64;

    loop {
        line.clear();
        let amount = input.read_until(b'\n', &mut line)?;
        if amount == 0 {
            break;
        }

        let original_len = line.len();
        let had_lf = line.last().copied() == Some(b'\n');
        if had_lf {
            line.pop();
            if line.last().copied() == Some(b'\r') {
                line.pop();
            }
        }

        if !is_ignored(&line) {
            let statement = parse_statement(&line).map_err(|error| {
                error.into_data_error(input.source().clone(), line_number)
            })?;
            tree.apply_statement(&statement, input.source(), line_number)?;
        }

        if had_lf {
            line_number = line_number.saturating_add(1);
            eof_line = line_number;
            eof_column = 1;
        } else {
            eof_line = line_number;
            eof_column = u64::try_from(original_len)
                .unwrap_or(u64::MAX)
                .saturating_add(1);
        }
    }

    tree.validate_eof(input.source(), eof_line, eof_column)?;

    let mut adapter = OutputAdapter::new(output);
    let result = tree.write_json(&mut adapter, compact);
    adapter.finish(result)
}

fn is_horizontal_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

fn is_ignored(line: &[u8]) -> bool {
    let mut start = 0_usize;
    while start < line.len() && is_horizontal_space(line[start]) {
        start += 1;
    }
    let mut end = line.len();
    while end > start && is_horizontal_space(line[end - 1]) {
        end -= 1;
    }
    let trimmed = &line[start..end];
    trimmed.is_empty() || trimmed == b"--"
}
