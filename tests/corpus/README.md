# Test directives

`tests/corpus.rs` parses every directive in this directory with the standard
parser and with the parser with extensions. It writes each tree as text, reads
the text again and compares the trees. `crates/roup-capi/tests/corpus.c` visits
every field of the same trees through the C API.

| File | Directives | Origin |
|---|---:|---|
| `openmp-builtin.txt` | 1,623 | tests of [ompparser](https://github.com/ouankou/ompparser), `eda1dc8be424` |
| `openmp-vv.txt` | 1,674 | [OpenMP_VV](https://github.com/OpenMP-Validation-and-Verification/OpenMP_VV), `4843b5ad559e` |
| `openmp-examples.txt` | 1,319 | [OpenMP Examples](https://github.com/OpenMP/Examples), `415024c36902` |
| `openmp-contracts.txt` | 70 | tests of ROUP's former compatibility layer for ompparser |
| `openacc-builtin.txt` | 1,587 | tests of [accparser](https://github.com/ouankou/accparser), `881143aadda4` |
| `openacc-vv.txt` | 1,195 | [OpenACCV-V](https://github.com/OpenACCUserGroup/OpenACCV-V), `b7c28b9cddbe` |
| `openacc-contracts.txt` | 41 | tests of ROUP's former compatibility layer for accparser |

The suites of ompparser and accparser held 15,584 directives. Each file has
every distinct one of its suite once per language. `LICENSES.md` has the
licenses.

A heading such as `[C++]` names the language of the directives behind it.
Indented lines behind a directive are what the parsers make of it:

- `= text`: the text of the tree, if it differs from the directive in more than
  spaces.
- `! code`: the standard parser rejects the directive.
- `+ text`: the parser with extensions accepts it nevertheless.
- `+ ! code`: only the parser with extensions rejects it.

To add a directive, write it below its heading and run

```bash
ROUP_UPDATE_CORPUS=1 cargo test --test corpus
```

Then read the difference: the command records whatever the parsers do.
