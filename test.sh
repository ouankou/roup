#!/usr/bin/env bash

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT_DIR"

for required_command in cargo cc c++ gfortran make mdbook rg; do
    if ! command -v "$required_command" >/dev/null 2>&1; then
        echo "error: required test command is unavailable: ${required_command}" >&2
        exit 1
    fi
done

cargo fmt --all --check
./scripts/audit_enum_safety.sh

# Other projects build the libraries without access to a registry.
if grep '^source = ' Cargo.lock; then
    echo "error: the workspace depends on crates of other projects" >&2
    exit 1
fi

cargo check --locked -p roup --all-targets
cargo check --locked --workspace --all-targets
cargo package --locked -p roup -p roup-derive --allow-dirty
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --all-targets

# The benchmarks are a package of their own.
cargo fmt --manifest-path benches/Cargo.toml --check
cargo clippy --locked --manifest-path benches/Cargo.toml --target-dir target \
    --all-targets -- -D warnings
cargo bench --locked --manifest-path benches/Cargo.toml --target-dir target \
    --no-run

RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
mdbook test docs/book
mdbook build docs/book

cargo build --locked --release -p roup-capi
make -C examples/c clean all run-all BUILD_TYPE=release
make -C examples/cpp clean all run-all BUILD_TYPE=release
make -C examples/fortran clean all
make -C examples/fortran run-all
