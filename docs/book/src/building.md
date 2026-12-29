# Building

ROUP is a Cargo workspace with three packages:

- `roup`: the complete safe Rust parser (`rlib` only)
- `roup-capi`: the C interface (`rlib`, `staticlib`, and `cdylib`)
- `roup-derive`: the derive macro behind the C interface

The packages use the Rust 2024 edition and need the latest stable Rust
release. Older releases are not supported. `rust-toolchain.toml` selects the
stable toolchain, and `rustup update stable` brings it up to date.

The root package is the default workspace member, so an ordinary build does
not compile the C interface:

```bash
cargo build --locked
```

Build the C interface with:

```bash
cargo build --locked --release -p roup-capi
```

The header is `crates/roup-capi/include/roup.h`.
