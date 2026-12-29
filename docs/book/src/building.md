# Building

ROUP is a Cargo workspace with two packages:

- `roup`: the complete safe Rust parser (`rlib` only)
- `roup-capi`: an optional C ABI (`rlib`, `staticlib`, and `cdylib`)

Both packages use the Rust 2024 edition and need the latest stable Rust
release. Older releases are not supported. `rust-toolchain.toml` selects the
stable toolchain, and `rustup update stable` brings it up to date.

The root package is the default workspace member, so an ordinary build does
not compile or link the ABI:

```bash
cargo build --locked
```

Build both packages when the ABI is required:

```bash
cargo build --locked --workspace
cargo build --locked --release -p roup-capi
```

The public C header is checked in at `crates/roup-capi/include/roup.h`. The ABI
build copies that exact file to its Cargo output directory; it does not generate
constants by scraping Rust source.
