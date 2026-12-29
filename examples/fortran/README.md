# Fortran examples

`roup_capi.f90` declares the functions of `roup.h` and the types that the two
examples need. Fortran has no unions, so it can read a clause's position and
kind only with more declarations of this sort.

```bash
make -C examples/fortran clean all run-all
```
