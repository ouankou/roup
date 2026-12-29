# Testing Guide

`test.sh` is the complete gate of the repository. It stops at the first missing
tool, malformed configuration or failing test:

```bash
./test.sh
```

It validates:

- formatting and the strict AST/unsafe-code audit;
- standalone `roup`, its publishable pure-Rust package, and complete-workspace checks;
- that the workspace needs no crates of other projects; the benchmarks do, and are
  a package of their own in [`benches`](benches);
- Clippy with warnings denied, Rust tests, benchmark compilation, and docs;
- the C header with C11 and C++17 compilers, and the trees of all directives in
  [`tests/corpus`](tests/corpus) as C and C++ read them;
- C, C++, and Fortran examples.

The complete Ubuntu job can be reproduced with an act-compatible Ubuntu 26.04
runner image:

```bash
act pull_request -W .github/workflows/ci.yml -j test \
  -P ubuntu-26.04=<ubuntu-26.04-act-image>
```

## Toolchain policy

ROUP supports only the latest stable Rust release. `rust-toolchain.toml`
selects it, and `rust-version` in the manifests names it, so that Cargo rejects
older compilers with a clear message. Raise `rust-version` in all manifests when
a new release comes out.

CI runs the complete `test.sh` gate on Ubuntu 26.04, and formatting, checks,
Clippy and the workspace tests on Windows 2025 and macOS 26. On pushes to
`main`, the Ubuntu job packages the documentation that the gate already built;
no separate job rebuilds it.
