# FAQ

## Does the Rust parser require a C toolchain?

No. `cargo build -p roup` builds the complete parser as safe Rust. The optional
`roup-capi` package is a separate consumer.

## What does an exact specification version mean?

It is an introduction ceiling. Syntax first standardized after the selected
version is rejected. Standardized older syntax remains accepted even if a
newer specification deprecated or removed it, which keeps maintained legacy
code parseable.

## Are spelling aliases preserved?

No. Standard aliases are accepted and canonicalized into one semantic AST
shape. Version compatibility is computed from typed parser provenance. The
checked name span can still select the exact spelling in the original source.

## What happens to unsupported host-language expressions?

Parsing fails with an `invalid-expression` diagnostic. A successful result
always contains a classified host-expression tree.

## Where is unsafe Rust used?

Only where C calls ROUP: `crates/roup-capi/src/boundary.rs` reads the source
that C passes and frees results. The parser forbids unsafe Rust.

## Who owns a result in C?

The caller, until `roup_free`. Everything that a result points to belongs to it.

## Why does no function give the text of a clause?

Clauses are trees. A program that needs the text can take it from the source,
because everything has its position.
