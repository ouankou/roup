/* Parses a directive and reads the values of its clauses. */
#include "roup.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(void) {
    const char source[] = "#pragma omp parallel num_threads(4) private(value)";
    const RoupParseResult *result =
        roup_parse_openmp(source, strlen(source), ROUP_HOST_STANDARD_C23,
                          ROUP_SOURCE_FORM_PRAGMA, NULL);
    if (result->error != NULL) {
        const RoupDiagnostic *error = result->error;
        fprintf(stderr, "column %zu: %.*s\n", error->primary.start.column,
                (int)error->message.length, error->message.data);
        roup_free(result);
        return EXIT_FAILURE;
    }

    const RoupOmpDirective *directive = &result->openmp->directive;
    if (directive->kind == ROUP_OMP_DIRECTIVE_KIND_PARALLEL)
        printf("parallel with %zu clauses\n", directive->clauses.count);
    for (size_t index = 0; index < directive->clauses.count; ++index) {
        const RoupOmpClausePayload *clause =
            &directive->clauses.items[index].payload;
        switch (clause->tag) {
        case ROUP_OMP_CLAUSE_PAYLOAD_NUM_THREADS:
            printf("num_threads with %zu expression\n",
                   clause->num_threads.nthreads.count);
            break;
        case ROUP_OMP_CLAUSE_PAYLOAD_PRIVATE:
            printf("private with %zu variable\n", clause->private_.count);
            break;
        default:
            printf("another clause\n");
            break;
        }
    }

    roup_free(result);
    return EXIT_SUCCESS;
}
