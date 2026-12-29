#!/usr/bin/env bash

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

failures=0

reject_matches() {
    local title="$1"
    shift

    local matches
    local status
    set +e
    matches="$(rg "$@")"
    status=$?
    set -e

    if (( status == 0 )); then
        echo "error: $title" >&2
        printf '%s\n' "$matches" >&2
        failures=1
    elif (( status != 1 )); then
        echo "error: audit search failed while checking: $title" >&2
        exit "$status"
    fi
}

for crate in src/lib.rs crates/roup-derive/src/lib.rs; do
    if ! rg -q '^#!\[forbid\(unsafe_code\)\]$' "$crate"; then
        echo "error: $crate must forbid unsafe code" >&2
        failures=1
    fi
done

if ! rg -q '^#!\[deny\(unsafe_code\)\]$' crates/roup-capi/src/lib.rs; then
    echo "error: the C interface must deny unsafe code by default" >&2
    failures=1
fi

if ! rg -q '^#\[allow\(unsafe_code\)\]$' crates/roup-capi/src/lib.rs; then
    echo "error: the C interface must keep unsafe code in one module" >&2
    failures=1
fi

reject_matches \
    "unsafe Rust is only permitted in crates/roup-capi/src/boundary.rs" \
    -n '\bunsafe[[:space:]]*(fn|extern|impl|trait|\{)' src crates/roup-capi/src \
    -g '*.rs' -g '!crates/roup-capi/src/boundary.rs'

reject_matches \
    "foreign pointer access is only permitted in the audited boundary module" \
    -n '(\*const|\*mut|slice::from_raw_parts|ptr::|\.as_ptr\(\))' \
    src crates/roup-capi/src -g '*.rs' -g '!boundary.rs' -g '!c_layout.rs' -g '!tests.rs'

reject_matches \
    "the pure Rust crate must not expose C/static library artifacts" \
    -n 'crate-type[[:space:]]*=.*(cdylib|staticlib)' Cargo.toml

reject_matches \
    "semantic Rust enums must not carry ABI representations or numeric discriminants" \
    -n '(^[[:space:]]*#\[repr\(|^[[:space:]]*[A-Za-z_][A-Za-z0-9_]*[[:space:]]*=[[:space:]]*-?[0-9])' \
    src/ast src/ir src/host -g '*.rs'

reject_matches \
    "opaque expression fallback nodes are forbidden" \
    -n '(ExpressionKind::Unparsed|\bUnparsed[[:space:]]*\(|\bComplex[[:space:]]*\()' src -g '*.rs'

reject_matches \
    "unknown/default host-language sentinels are forbidden" \
    -n 'Language::Unknown|Unknown[[:space:]]*=[[:space:]]*[0-9]|impl Default for Language' \
    src -g '*.rs'

reject_matches \
    "presentation-only formatting flags are forbidden in semantic AST data" \
    -n '\b(space_after_colon|comma_separated)\b' src/ast src/ir src/parser -g '*.rs'

reject_matches \
    "normalization and render/reparse repair paths are forbidden" \
    -n '(ClauseNormalizationMode|merge_clauses|openmp_normalization|render[^[:space:]]*_and_parse|unparse[^[:space:]]*_and_parse)' \
    src tests -g '*.rs'

reject_matches \
    "removed in-core C ABI implementation files must not be referenced" \
    -n '(src/c_api|roup_constants\.h|constants_gen|cargo run[^\n]*--bin gen)' \
    Cargo.toml README.md docs examples scripts test.sh .github \
    -g '*.rs' -g '*.toml' -g '*.md' -g '*.c' -g '*.cpp' -g '*.h' -g '*.sh' -g '*.yml' -g 'Makefile' \
    -g '!audit_enum_safety.sh'

if (( failures != 0 )); then
    exit 1
fi

echo "strict AST and safety audit passed"
