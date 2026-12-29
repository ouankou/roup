# ROUP

ROUP is a strict, safe Rust parser for OpenMP and OpenACC directives in C,
C++, and Fortran source forms.

[![Documentation](https://img.shields.io/badge/docs-roup.ouankou.com-blue)](https://roup.ouankou.com)

## Design

- Successful parses contain canonical typed directive, clause, selector,
  locator, and host-expression data.
- Unknown syntax, malformed payloads, invalid combinations, and trailing input
  are structured hard errors.
- Exact specification modes reject features introduced later but continue to
  accept standardized historical syntax, including syntax later deprecated or
  removed.
- Specification aliases are recognized at the grammar boundary and lowered to
  one semantic AST shape.
- The complete Rust parser forbids unsafe code and builds independently of the
  C interface.

## Rust quick start

```toml
[dependencies]
roup = "0.8"
```

```rust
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

Build only the safe Rust parser with `cargo build -p roup`.

## C interface

`crates/roup-capi` gives C the same trees as structs, enums and tagged unions.
One call parses a directive, and one frees the result:

```c
const RoupParseResult *result = roup_parse_openmp(
    text, length, ROUP_HOST_STANDARD_C23, ROUP_SOURCE_FORM_PRAGMA, NULL);
/* result->error, or result->openmp->directive.clauses.items[0] ... */
roup_free(result);
```

[`roup.h`](crates/roup-capi/include/roup.h) is generated from the Rust types,
and the [tutorial](docs/book/src/c-tutorial.md) explains it.

## Validation

The repository gate is fail-fast and never skips a missing prerequisite:

```bash
./test.sh
```

It checks formatting, safety invariants, the standalone publishable Rust
package, Clippy, Rust tests and documentation, and the C/C++/Fortran examples.
[`tests/corpus`](tests/corpus) has the directives of the test suites of ompparser
and accparser. The gate parses all of them, and reads their trees in C and C++.

## License

BSD-3-Clause. See [LICENSE](LICENSE).
