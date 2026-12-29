# Architecture

ROUP has one semantic parser implementation and two delivery layers.

## Safe Rust parser

The workspace root package is the complete parser. It accepts an explicit
dialect version policy, host-language profile, and source form, and returns a
typed OpenMP or OpenACC AST. Every expression and structured clause payload is
parsed before the result is returned. Unknown syntax, invalid combinations,
unsupported host syntax, and trailing input are hard errors.

The root crate builds only an `rlib` and has `#![forbid(unsafe_code)]`. Its
semantic enums have Rust-native layouts and no ABI discriminants. Syntax that
was standardized by an older specification remains accepted by later exact
version modes. Standard aliases are recognized at the parser boundary and map
to one canonical semantic node.

Parsing is organized into four boundaries:

1. The source-form lexer validates the pragma or Fortran sentinel and line
   continuation rules.
2. The grammar recognizes directive and clause syntax without inventing
   defaults for malformed input.
3. Semantic construction creates the typed AST and host-expression trees.
4. Availability and context validation intersect every used feature with the
   configured specification and reject invalid clause, nesting, and association
   combinations.

Diagnostics carry stable codes and checked UTF-8 byte, line, and column spans.

## C interface

`crates/roup-capi` is a separate package. The parser never depends on it.

`#[derive(CLayout)]` from `crates/roup-derive` gives each type of the tree a
second type with the memory layout of C, and the conversion to it. The Rust
types stay as they are. A result for C owns all memory that it points to, so
one call frees it, and there is no global state.

The derive also describes the types. `crates/roup-capi/tests/c_interface`
generates `roup.h` from the descriptions, so a new clause needs no work here:

```bash
ROUP_UPDATE_HEADER=1 cargo test -p roup-capi
```

The same test generates a program that prints trees through the header. It
compares its output with `{:?}` in Rust for all directives in `tests/corpus`.

Unsafe code is only in `crates/roup-capi/src/boundary.rs`: it reads the source
that C passes, and it frees results.
