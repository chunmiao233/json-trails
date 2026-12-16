# json-trails

Turn JSON into greppable assignments and back without losing number precision, stream large files, and pinpoint errors by line and column.

```bash
printf '%s\n' '{"user":{"name":"Ada","id":7}}' | json-trails | grep -F '.name =' | json-trails -u --compact
# {"user":{"name":"Ada"}}
```

```bash
cargo install --locked --path .
```

`json-trails` is a single-binary, offline tool that expands JSON into one assignment per line and reconstructs JSON from all or selected assignment lines. It preserves original number tokens, processes line- and array-oriented streams incrementally, and reports deterministic diagnostics with source, line, byte column, and repair hints.

## 中文介绍

json-trails 是一个单文件 Rust 命令行工具，思路和 gron 一样：把 JSON 展开成一行一条的赋值语句，这样就能用 grep、awk、sort 这些文本工具来查、筛、改 JSON；再把选中的赋值行喂回去，又能无损还原成 JSON。它逐字保留原始数字写法（大整数和 `0.30000000000000004` 这类小数都不会被改掉），支持流式处理大文件和 NDJSON，输入有错时会给出带来源、行号、列号和修复提示的诊断。它是 gron 的独立 Rust 实现，适合在脚本和管道里处理 JSON。

## Installation

From the repository root, build and install the release binary with:

```bash
cargo install --locked --path .
```

GitHub Releases provide archives for these targets:

- `x86_64-unknown-linux-gnu`
- `aarch64-apple-darwin`

Archive names are `json-trails-<version>-<target>.tar.gz`. Each archive contains only the single `json-trails` executable. Download the archive and `SHA256SUMS` from the same GitHub Release, and verify the archive in one directory with:

```bash
grep json-trails-<version>-<target>.tar.gz SHA256SUMS | sha256sum -c -
```

On macOS, use `shasum -a 256 -c -` in place of `sha256sum -c -`.

## Command line

```text
json-trails [-m | -c] [--no-sort] [-s | --stream-array] [--] [FILE|-]
json-trails -u [-m] [--compact] [--] [FILE|-]
json-trails -h | --help | --version
```

With no file operand, or with a single `-`, input is read from standard input. Any other operand names one local file. Options must precede the optional file operand, and `--` ends option parsing so that a file name beginning with `-` can be given. HTTP(S) URLs, regardless of scheme case, are rejected.

| Option | Mode | Effect |
|---|---|---|
| `-u`, `--ungron` | Reverse | Reconstruct JSON from assignment lines. |
| `-s`, `--stream` | Forward | Read one JSON value per physical line and expand them as an array. |
| `--stream-array` | Forward | Read one top-level JSON array incrementally and expand each element as it is completed. |
| `--no-sort` | Forward | Preserve object member order from the input instead of default sorting. |
| `-m`, `--monochrome` | Forward and reverse | Force monochrome output. |
| `-c`, `--colorize` | Forward | Force ANSI color, including when stdout is a pipe. |
| `--compact` | Reverse | Emit compact JSON instead of two-space-indented JSON. |
| `-h`, `--help` | Standalone | Print help and exit 0. |
| `--version` | Standalone | Print `json-trails 0.1.0` and exit 0. |

All options are boolean. Short options cannot be combined, switches cannot be repeated even through synonyms, options do not take values, and extra positional operands are rejected. Help and version must be used alone. Invalid command lines exit 2. There are no configuration files, output-file options, network options, proxies, TLS options, executable-name aliases, or script hooks.

All input and output are UTF-8 without a BOM. Output always uses LF line endings and ends with LF, including on Windows.

## Expansion format

For the input:

```json
{"z":null,"a":[{"x.y":"A\nB"},[]],"0":false}
```

the monochrome forward output is byte-for-byte:

```text
json = {};
json.a = [];
json.a[0] = {};
json.a[0]["x.y"] = "A\nB";
json.a[1] = [];
json.z = null;
json["0"] = false;
```

Every JSON node produces exactly one assignment. Parents appear before children in depth-first order. Non-empty and empty containers are first declared as `{}` or `[]`, and a root scalar produces one line. Every generated line has the form `<path> = <rhs>;` with exactly one ASCII space on each side of `=` and no leading or trailing whitespace.

A path starts with lowercase `json`. A bare dot key may begin with `$`, `_`, or a Unicode `Lu`, `Ll`, `Lm`, `Lo`, or `Nl` character; subsequent characters may also use `Mn`, `Mc`, `Nd`, and `Pc`. The following case-sensitive words cannot be bare:

```text
break case catch class const continue debugger default delete do else
export extends false finally for function if import in instanceof new
null return super switch this throw true try typeof var void while with yield
```

Other keys must use a JSON string in brackets, such as `json[""]`, `json["class"]`, or `json["a.b"]`. Bracket string keys and array indexes are distinct: `json["0"]` addresses object key `"0"`, while `json[0]` addresses array index zero. Array indexes are written in canonical decimal without signs, leading zeroes, fractions, or an empty index. Reverse input accepts `json["a"]` as the same address as `json.a`.

Strings use double quotes and the full JSON escape syntax on input, including `\/`, `\uXXXX`, and valid surrogate pairs. On output, quotation mark, reverse solidus, backspace, form feed, newline, carriage return, and tab are written as `\"`, `\\`, `\b`, `\f`, `\n`, `\r`, and `\t`. Other U+0000–U+001F characters, U+007F–U+009F characters, U+2028, and U+2029 are written as `\uXXXX` with uppercase hexadecimal digits. All other characters are emitted as raw UTF-8, including `/`, CJK characters, emoji, and `<>&`. No Unicode normalization is performed.

Numbers are preserved as their exact legal source token, including `-0`, `1.2300E+02`, integers beyond `u64`, and extreme exponents such as `1e400` or `1e-999`. They are never converted through floating point. Booleans and `null` are always lowercase and unquoted.

By default, object keys whose form can use dot notation are emitted before bracketed-string keys. Within each group, ordering is ascending UTF-8 byte order of the bare key or the canonically escaped quoted string, with a shorter prefix first. Arrays always use numeric index order (`2` before `10`). Each complete child subtree stays contiguous. `--no-sort` changes only object traversal to the input member order; arrays remain numeric.

## Strict JSON domain

Whole-document mode and the values inside streaming modes follow strict JSON grammar. A single document may contain leading and trailing JSON whitespace (`SP`, `HT`, `CR`, `LF`) and must contain exactly one value. The root may be a scalar. Empty documents, trailing content, invalid UTF-8, a BOM, comments, trailing commas, unpaired surrogates, `NaN`, `Infinity`, and duplicate keys in the same decoded object are rejected. Duplicate detection is based on decoded keys, so `"a"` and `"\u0061"` conflict, and the diagnostic points to the second key.

Container depth is limited to 128. A scalar root has depth 0 and entering every object or array adds one. In `--stream`, the synthetic outer array does not change the per-record tree rule; in `--stream-array`, the outer array counts toward the limit. Array and path indexes are restricted to the inclusive range `0` through `4,294,967,295`; limits are checked before arithmetic, and lengths and counters use at least 64 bits.

Round-trip acceptance covers only this valid domain. Two results must have the same value types, object key sets, arrays in the same order, and decoded Unicode scalar sequences. Number tokens must match exactly as well as their decimal values, so losing negative zero, exponent spelling, or trailing decimal zeroes is a failure.

## Reading modes and memory behavior

| Mode | Input | Memory and output behavior |
|---|---|---|
| Default forward | One JSON document | Reads and validates the entire document before writing. It retains the document tree and sorting indexes. On any data error, stdout is empty. Large objects therefore require memory proportional to the tree. |
| `-s`, `--stream` | One JSON value per physical line | Writes `json = [];`, then expands records as `json[0]`, `json[1]`, and so on. Equivalent to loading all input values into an array and expanding it. Only the current record's tree and sort indexes are retained. |
| `--stream-array` | One top-level JSON array, possibly across lines | Confirms the first non-whitespace character is `[`, writes `json = [];`, then emits each completed element. Output is byte-identical to whole-document expansion of the same array with the same options. Only the current element's tree and sort indexes are retained. |

In line mode, LF, CRLF, and a final line without a terminator are accepted. A final newline does not create an extra record. A blank or whitespace-only line is an error. An empty file is a valid empty stream and emits only `json = [];`. In array mode, `[]` (including with interior whitespace) emits only the declaration, while a completely empty input or a non-array root is an error. Strings, nested brackets, commas, and escapes inside the streamed array are handled correctly, and missing elements, missing closing brackets, trailing commas, and non-whitespace after the closing bracket are rejected.

Both streaming modes enforce an 8 MiB (`8,388,608` byte) limit on each raw record, including surrounding whitespace. For line mode, the LF or CRLF terminator is removed before counting. For array mode, the record is bounded by bytes between same-level separators, and pure whitespace inside an empty array is skipped. The limit is checked while reading, before unbounded buffering.

Each record is fully validated before it is output. The declaration and each completed record are flushed immediately, without waiting for the next record or EOF. Streaming supports non-seekable stdin and does not map, pre-scan, spool to a temporary file, or globally sort the input. Space varies with the largest current record, nesting depth, fixed I/O buffers, counters, and current path rather than total input size.

After the first streaming error, the process stops, keeping the declaration and all previously completed records already written; the bad record and everything after it are not output. Garbage after the array's closing bracket also leaves already-written output in place. Streaming is therefore intentionally different from whole-document and reverse modes, which emit nothing on data failure. Reverse mode has no 8 MiB line limit, but retains the result tree and longest input line; whole-document forward mode likewise holds the full tree.

## Reverse reconstruction and merging

Reverse mode reads assignment lines incrementally and updates one tree. LF, CRLF, and a final line without a newline are accepted. Lines containing only spaces or horizontal tabs are ignored, as are lines whose spaces/horizontal-tab-trimmed content is exactly `--` (a common grep separator). If no valid assignment is present, the input is a data error. The root name must be exactly lowercase `json` and is omitted from the result.

Statements may omit parent declarations, arrive out of order, repeat an address, or come from another tool as long as they obey the statement grammar. One assignment per physical line is required, a semicolon is mandatory, and inline comments, multiple statements per line, single quotes, expressions, multi-line statements, and non-empty container right-hand sides are rejected. Raw ESC bytes are not accepted, so colorized forward output must never be fed directly to reverse mode.

Merging follows the state of each path from left to right:

| Existing state | New requirement | Result |
|---|---|---|
| Missing | A scalar, container declaration, or path continuation | Store the value, or create the required object/array and continue. |
| Scalar, including `null` | Scalar | The later assignment overwrites it, and the type may change. Explicit `null` also overwrites an old scalar in an array slot. |
| Scalar, including `null` | Container or deeper path | Replace it with the required container and continue inserting. |
| Container | Same container declaration or same-kind continuation | Merge and retain existing children; an empty declaration never clears an existing container. |
| Container | Scalar, different container, or different-kind continuation | Report a conflict at the first incompatible path segment and exit 4. |

Arrays have length equal to the highest assigned index plus one. Missing positions are not materialized until the final output, where they become `null`. Existing values are never overwritten merely because a gap exists, and explicit `null` is distinct from a missing slot. Storage is sparse, so a large index does not allocate an array of that length. At EOF, if the tree's total number of slots that would need filling exceeds `1,000,000`, reverse mode exits 4 before writing anything; exactly `1,000,000` is allowed. Temporary gaps that are later filled do not count as final holes.

All parsing and merge checks must succeed before anything is written. Default reverse output uses two-space indentation, one child per line in non-empty containers, commas after preceding items, one space after each colon, and closing brackets aligned with their parent level; empty containers stay on one line. `--compact` removes all whitespace outside strings and keeps only the final LF. Object keys are emitted in ascending decoded-key UTF-8 byte order, without the dot-first/bracket-second grouping used by forward expansion. Numbers and strings use the same escaping and exact-token rules as forward mode.

When lines are filtered before reverse mode, only the remaining statements contribute to the result. Missing parents are inferred, missing array positions become `null`, and incompatible surviving statements fail rather than silently replacing a container. The opening pipeline example restores only the selected `.name` assignment.

## Color

Forward color is enabled automatically only when stdout is a terminal, `NO_COLOR` is unset or empty, and `TERM` is not `dumb`. `-m` forces monochrome; `-c` forces ANSI color even through a pipe. The two are mutually exclusive, and `-c` is invalid in reverse mode.

Color applies SGR sequences to individual tokens:

| Tokens | SGR code |
|---|---|
| Root name and bare keys | `1;34` |
| Quoted keys and string values | `33` |
| Numbers and array indexes | `31` |
| Booleans and `null` | `36` |
| Empty `{}` and `[]` containers | `35` |

Each colored token is preceded by `ESC[<code>m` and followed by `ESC[0m`. Punctuation and whitespace remain uncolored. Removing all style sequences yields exactly the same bytes as `-m`. Color is display-only: reverse mode, help, version, and errors are always uncolored, and reverse mode rejects ESC bytes rather than stripping them.

## Exit status and diagnostics

The process uses only these exit statuses:

| Status | Meaning |
|---|---|
| `0` | Success. Normal execution writes nothing to stderr. A downstream early close causing stdout `BrokenPipe` is silent and exits 0. |
| `2` | Command-line error. The diagnostic identifies the offending argument and points to `--help`. |
| `3` | File open, read, write, or flush failure. The diagnostic identifies the source, operation, and operating-system reason. |
| `4` | Data, syntax, encoding, duplicate-key, depth, resource-limit, or merge-conflict error. |

Only the first data error is reported. Data diagnostics are in English and contain the program name, source path or `<stdin>`, 1-based physical line number, 1-based UTF-8 byte column, a short reason, and an actionable hint. Unclosed syntax is located at the expected position; EOF is located at the next byte. Streaming record errors also include the 1-based record number, and multi-line array errors use the absolute file line and column. Merge conflicts name the normalized path, the old type, and the new requirement, and point to the first byte of the conflicting path segment (or the root start for a root conflict). Limit errors state the threshold. Control characters in file names or paths are escaped. Diagnostics never print a panic, backtrace, whole user input, or raw terminal control characters.

For example, if line 2 is `json.a = 2` without a semicolon, the diagnostic is of this form:

```text
json-trails: <stdin>:2:11: expected ';' after value
hint: end each assignment with a semicolon
```

Data output goes only to stdout and diagnostics go only to stderr. Whole-document and reverse modes leave stdout empty after a data error; streaming modes retain only the successfully written prefix described above.

### Pipes and exit status

Most shells report the exit status of the last command in a pipeline. If an upstream `json-trails` fails but a downstream command succeeds, the pipeline may still appear successful. Use Bash/Zsh `set -o pipefail`, inspect `PIPESTATUS` in Bash, or check each stage when correctness matters. Streaming failures can leave valid partial output, so the exit status must be checked rather than inferred from non-empty stdout.

## Relationship to gron v0.7.1

The fixed behavioral reference is `tomnomnom/gron` v0.7.1, distributed under the MIT License. `json-trails` is an independent Rust implementation written from observed behavior and public documentation; it does not copy or translate upstream implementation code and neither depends on nor invokes the original project at build time or run time.

Compatibility is limited to the protocol documented here. In particular:

- The command grammar is strict: no combined or repeated switches, no aliases selected from `argv[0]`, no value-taking options, no extra operands, and only stdin or one local file. HTTP(S) input, networking, proxies, and TLS are absent.
- There is no `-j`/`--json`, `-v`/`--values`, custom root name, arbitrary indentation setting, output-file option, or configuration file.
- JSON and assignment parsing are stricter, including duplicate decoded-key rejection, exact original number tokens, the 128-container depth limit, index bounds, and streaming record limits.
- `--stream-array`, `--compact`, sparse reverse gap accounting, strict merge-conflict rules, deterministic diagnostics, and the fixed exit statuses are defined by this project.
- Output color follows the explicit tty/`NO_COLOR`/`TERM`/`-m`/`-c` policy above; reverse rejects ANSI input instead of stripping or interpreting it.
- Object ordering and reverse object-key ordering are exactly as specified here, and unfiltered or edited statements are reconstructed solely from the statements that remain.

Behavior outside this documented compatibility domain or outside the listed commands is not promised.

## License and attribution

`json-trails` is licensed under the MIT License; see `LICENSE`. Third-party dependencies and their licenses are listed in `THIRD_PARTY_NOTICES.md`. The behavioral reference project is `tomnomnom/gron` v0.7.1, also MIT-licensed; this attribution does not imply that upstream code is included in this repository or binary.
