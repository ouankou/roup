/* Reads the tree of an expression, and shows an error. */
#include "roup.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static const RoupParseResult *parse(const char *source) {
    const RoupOpenMpVersion version = ROUP_OPEN_MP_VERSION_V6_0;
    return roup_parse_openmp(source, strlen(source), ROUP_HOST_STANDARD_C23,
                             ROUP_SOURCE_FORM_PRAGMA, &version);
}

static void print(const RoupExpr *expression) {
    const RoupExprKind *kind = &expression->kind;
    switch (kind->tag) {
    case ROUP_EXPR_KIND_NAME: {
        const RoupNameSegmentList *segments = &kind->name.segments;
        const RoupString name = segments->items[segments->count - 1].identifier;
        printf("%.*s", (int)name.length, name.data);
        break;
    }
    case ROUP_EXPR_KIND_LITERAL:
        if (kind->literal.tag == ROUP_LITERAL_INTEGER)
            printf("%llu", (unsigned long long)kind->literal.integer.value.low);
        break;
    case ROUP_EXPR_KIND_BINARY:
        putchar('(');
        print(kind->binary.left);
        fputs(kind->binary.op == ROUP_BINARY_OP_MULTIPLY ? " times " : " and ",
              stdout);
        print(kind->binary.right);
        putchar(')');
        break;
    default:
        fputs("...", stdout);
        break;
    }
}

int main(void) {
    const RoupParseResult *result = parse("#pragma omp parallel if(n * 2)");
    if (result->openmp == NULL)
        return EXIT_FAILURE;
    const RoupOmpClausePayload *clause =
        &result->openmp->directive.clauses.items[0].payload;
    if (clause->tag != ROUP_OMP_CLAUSE_PAYLOAD_IF)
        return EXIT_FAILURE;
    print(&clause->if_);
    putchar('\n');
    roup_free(result);

    result = parse("#pragma omp parallel if(n *)");
    if (result->error == NULL)
        return EXIT_FAILURE;
    const RoupDiagnostic *error = result->error;
    printf("column %zu: %.*s\n", error->primary.start.column,
           (int)error->message.length, error->message.data);
    roup_free(result);
    return EXIT_SUCCESS;
}
