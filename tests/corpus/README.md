# Test directives

`tests/corpus.rs` parses every directive in this directory. It writes each tree
as text, reads the text again and compares the trees.
`crates/roup-capi/tests/c_interface` reads the same trees in C, and fails if a
form of the tree occurs in none of them.

| File | Directives | Origin |
|---|---:|---|
| `openmp-builtin.txt` | 1,623 | tests of [ompparser](https://github.com/ouankou/ompparser), `eda1dc8be424` |
| `openmp-vv.txt` | 1,674 | [OpenMP_VV](https://github.com/OpenMP-Validation-and-Verification/OpenMP_VV), `4843b5ad559e` |
| `openmp-examples.txt` | 1,319 | [OpenMP Examples](https://github.com/OpenMP/Examples), `415024c36902` |
| `openmp-contracts.txt` | 82 | tests of ROUP's former compatibility layer for ompparser, and names of directives |
| `openmp-forms.txt` | 124 | forms of the tree that the other files lack |
| `openacc-builtin.txt` | 1,587 | tests of [accparser](https://github.com/ouankou/accparser), `881143aadda4` |
| `openacc-vv.txt` | 1,195 | [OpenACCV-V](https://github.com/OpenACCUserGroup/OpenACCV-V), `b7c28b9cddbe` |
| `openacc-contracts.txt` | 41 | tests of ROUP's former compatibility layer for accparser |
| `openacc-forms.txt` | 14 | forms of the tree that the other files lack |

The suites of ompparser and accparser held 15,584 directives. Each file has
every distinct one of its suite once per language. `LICENSES.md` has the
licenses.

A heading such as `[C++]` names the language of the directives behind it. Its
standard is the latest one unless the heading says another.
An indented line behind a directive is what the parser makes of it:

- `= text`: the text of the tree, if it differs from the directive in more than
  spaces.
- `? code`: the directive breaks a rule of the specification.
- `! code`: the text is no directive.

To add a directive, write it below its heading and run

```bash
ROUP_UPDATE_CORPUS=1 cargo test --test corpus
```

Then read the difference: the command records whatever the parser does.
