# C tutorial

`crates/roup-capi` is the C interface. Build it and compile a program with its
header:

```bash
cargo build --release -p roup-capi
cc -std=c11 -Icrates/roup-capi/include app.c -Ltarget/release -lroup_capi -o app
```

This makes a shared and a static library. The loader has to find the shared
one, for example with `LD_LIBRARY_PATH=target/release`.

The interface has no version number while it is experimental. It changes
freely, so compile a program with the header of the library that it uses.

## Parse, read, free

```c
#include "roup.h"

#include <stdio.h>
#include <string.h>

int main(void) {
    const char source[] = "#pragma omp parallel num_threads(4) private(value)";
    const RoupParseResult *result =
        roup_parse_openmp(source, strlen(source), ROUP_HOST_STANDARD_C23,
                          ROUP_SOURCE_FORM_PRAGMA, NULL);
    if (result->error != NULL) {
        const RoupString message = result->error->message;
        fprintf(stderr, "%.*s\n", (int)message.length, message.data);
    } else {
        const RoupOmpDirective *directive = &result->openmp->directive;
        for (size_t index = 0; index < directive->clauses.count; ++index) {
            const RoupOmpClausePayload *clause =
                &directive->clauses.items[index].payload;
            if (clause->tag == ROUP_OMP_CLAUSE_PAYLOAD_PRIVATE)
                printf("%zu private variables\n", clause->private_.count);
        }
    }
    roup_free(result);
    return 0;
}
```

There are three functions. `roup_parse_openmp` and `roup_parse_openacc` give a
result, and `roup_free` frees it with everything that it points to. The last
argument of the first two is a version of the specification, or null to accept
the syntax of all versions.

A directive can have the right syntax and still break a rule, such as `target`
with a `shared` clause, or need a newer version than the requested one. That is
no error: the member `violation` next to `directive` points to a diagnostic for
the first broken rule. It is null for a valid directive. An argument that means
nothing, such as `collapse(0)`, is an error.

## The tree

A result is a tree of constant structs, the same as in the Rust crate:

- A list has the number of its items and a pointer to them.
- A value that can be missing is a pointer, which is null then.
- A value of several forms has a tag and a union. The member of the union for
  the tag `ROUP_OMP_CLAUSE_PAYLOAD_SAFELEN` is `safelen`. A form without a value
  has no member.
- A member whose name would be a keyword of C or C++ ends with `_`.

Expressions, types and names are trees as well. Text appears only where a
program can choose it freely, as in identifiers and string literals. Every
directive, clause, expression and type has its position in the source; so has
an error.

In C++ a smart pointer can call `roup_free`; see `examples/cpp`. Fortran can
call the functions with `bind(C)`; see `examples/fortran`.
