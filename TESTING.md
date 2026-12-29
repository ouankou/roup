# Testing Guide

The repository has two fail-fast validation entry points. Neither script skips
missing tools, missing submodules, malformed configuration, or failing test
families.

## Complete repository gate

```bash
git submodule update --init --recursive
./test.sh
```

`test.sh` validates:

- formatting and the strict AST/unsafe-code audit;
- standalone `roup`, its publishable pure-Rust package, and complete-workspace checks;
- Clippy with warnings denied, Rust tests, benchmark compilation, and docs;
- the checked C header with C11 and C++17 compilers;
- release builds and the complete, unchanged pinned upstream ctest suites for
  the `ompparser` and `accparser` adapters;
- C, C++, and Fortran examples.

All native prerequisites and both parser submodules are required. In
particular, `clang-format` is part of the upstream C/C++ round-trip oracle and
is required explicitly rather than relying on a runner-image default. A
missing prerequisite is an error.

At the currently pinned revisions, the ompparser build registers all 1,534
upstream tests plus three local contract tests (1,537 total), and the accparser
build registers all 918 upstream tests plus two local contract/audit tests (920
total). The compatibility gate does not rewrite fixtures or expected output,
select a reduced manifest, disable tests, or allow failures. CTest runs in
verbose mode so CI records every invoked test command. After each suite,
`scripts/verify_ctest_execution.py` hard-fails unless the CTest JUnit receipt
contains every expected test exactly once with no failure, error, or skip.

The complete Ubuntu job can be reproduced with an act-compatible Ubuntu 26.04
runner image:

```bash
act pull_request -W .github/workflows/ci.yml -j test \
  -P ubuntu-26.04=<ubuntu-26.04-act-image>
```

## Toolchain policy

ROUP supports only the latest stable Rust release. `rust-toolchain.toml`
selects it, and `rust-version` in the manifests names it, so that Cargo rejects
older compilers with a clear message. Raise `rust-version` in both manifests
when a new release comes out.

CI runs the complete `test.sh` gate on Ubuntu 26.04, and formatting, checks,
Clippy and the workspace tests on Windows 2025 and macOS 26. On pushes to
`main`, the Ubuntu job packages the documentation that the gate already built;
no separate job rebuilds it.
