# Getting started

## Rust-only parser

Build and test the safe parser without the C interface:

```bash
cargo build -p roup
cargo test -p roup
```

A parser configuration always names the host-language standard and source
form. `VersionPolicy::Any` accepts the union of standardized historical syntax;
an exact configuration enforces an introduction ceiling.

```rust,ignore
use roup::api::OpenMpConfig;
use roup::version::{CStandard, HostLanguageProfile, SourceForm};

let parser = OpenMpConfig::new(
    HostLanguageProfile::C(CStandard::C23),
    SourceForm::Pragma,
)?
.parser();

let parsed = parser.parse("#pragma omp parallel private(value)")?;
assert_eq!(parsed.directive().kind().as_str(), "parallel");
assert_eq!(parsed.directive().clauses().len(), 1);
# Ok::<(), Box<dyn std::error::Error>>(())
```

## C interface

```bash
cargo build -p roup-capi --release
```

Include `crates/roup-capi/include/roup.h` and link `libroup_capi`; see the
[C tutorial](c-tutorial.md).

## Complete repository validation

`./test.sh` is fail-fast. It requires all native toolchains, then checks
formatting, lints, Rust tests, the C interface with every directive in
`tests/corpus`, documentation, and all language examples.
