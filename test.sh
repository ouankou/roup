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

cargo check --locked -p roup --all-targets
cargo check --locked --workspace --all-targets
cargo package --locked -p roup -p roup-derive --allow-dirty
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --all-targets
cargo bench --locked --workspace --no-run

RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
mdbook test docs/book
mdbook build docs/book

cargo build --locked --release -p roup-capi
cc -std=c11 -Wall -Wextra -Werror -Icrates/roup-capi/include \
    -fsyntax-only crates/roup-capi/tests/header_c11.c
c++ -std=c++17 -Wall -Wextra -Werror -Icrates/roup-capi/include \
    -fsyntax-only crates/roup-capi/tests/header_cpp17.cpp
cc -std=c11 -Wall -Wextra -Werror -Icrates/roup-capi/include \
    crates/roup-capi/tests/corpus.c -Ltarget/release -lroup_capi \
    -Wl,-rpath,"$ROOT_DIR/target/release" -o target/release/capi-corpus
target/release/capi-corpus tests/corpus/*.txt
target/release/capi-corpus --print tests/corpus/*-contracts.txt |
    diff -u crates/roup-capi/tests/contracts.txt -

make -C examples/c clean all run-all BUILD_TYPE=release
make -C examples/cpp clean all run-all BUILD_TYPE=release
make -C examples/fortran clean all
make -C examples/fortran run-all
