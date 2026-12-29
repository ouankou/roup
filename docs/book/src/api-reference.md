# API reference

## Rust

The stable entry points are organized by responsibility:

- `roup::api`: configured OpenMP and OpenACC parser facades and parse results
- `roup::ast`: canonical typed directive and clause nodes
- `roup::host`: typed C, C++, and Fortran expression syntax
- `roup::ir`: shared typed clause components such as expressions, variables,
  locators, modifiers, and reduction operators
- `roup::version`: specification policies, host profiles, and source forms
- `roup::diagnostic` and `roup::source`: stable hard errors and checked spans
- `roup::validation`: semantic facts and stateful region validation

The parser requires an explicit host profile and source form. A parse returns
one dialect-specific result or one `Diagnostic`; it never returns a partial AST.
Generate the complete item-level API with:

```bash
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p roup --no-deps
```

## C

`crates/roup-capi/include/roup.h` declares three functions and the types of the
trees; see the [C tutorial](c-tutorial.md).
