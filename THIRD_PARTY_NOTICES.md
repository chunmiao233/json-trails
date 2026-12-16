# Third-Party Notices

`json-trails` 0.1.0 is distributed under the MIT License; see `LICENSE`.
This file identifies the direct third-party Rust dependencies and the project
used as a behavioral reference.

## Direct Rust dependencies

The direct dependencies are pinned in `Cargo.toml` and are used unmodified
with their default features. Their exact dependency versions and checksums
are fixed by `Cargo.lock`.

| Component | Version | Purpose | License |
| --- | --- | --- | --- |
| [`serde_json`](https://crates.io/crates/serde_json/1.0.145) | 1.0.145 | Decodes isolated JSON string tokens | MIT OR Apache-2.0 |
| [`unicode-general-category`](https://crates.io/crates/unicode-general-category/1.0.0) | 1.0.0 | Supplies Unicode General_Category classification for path identifiers | MIT |

`serde_json` is dual-licensed under MIT or Apache-2.0. The MIT alternative is
reproduced below. `unicode-general-category` is licensed under MIT.

Transitive crates selected by Cargo are recorded, without modification, in
the committed `Cargo.lock`. They remain subject to their respective upstream
licenses and copyright notices. No path, Git, vendored, optional, build, or
platform-specific dependency is used by `json-trails`.

## Behavioral reference: gron v0.7.1

- Project: [`tomnomnom/gron`](https://github.com/tomnomnom/gron/tree/v0.7.1)
- Behavioral baseline: `v0.7.1`
- License: MIT
- Copyright: Copyright (c) 2014 Tom Hudson

`gron` is a behavioral reference only. It is not vendored, linked, executed,
or otherwise included in the `json-trails` build or runtime. Its public
documentation, observable input/output behavior, and publicly described test
cases were consulted to understand compatibility requirements.

`json-trails` is an independent Rust implementation. Its source code, tests,
and test fixtures were written independently; no `gron` source code or test
data was copied or translated line by line. The compatibility scope and
intentional differences are those specified for `json-trails`, not an
unqualified promise of equivalence with every `gron` command. The `gron`
project and its author do not endorse `json-trails`.

## MIT License text

The following MIT notice applies to the MIT-licensed third-party components
identified above and to the `gron` behavioral reference attribution:

```text
Copyright (c) 2016 Serde Developer Community
Copyright (c) Yevhenii Reizner and contributors
Copyright (c) 2014 Tom Hudson

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
