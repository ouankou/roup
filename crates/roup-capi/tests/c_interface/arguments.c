/* Tests the arguments of the functions. */
#include "roup.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CHECK(condition)                                                       \
    do {                                                                       \
        if (!(condition)) {                                                    \
            fprintf(stderr, "line %d: %s\n", __LINE__, #condition);            \
            exit(EXIT_FAILURE);                                                \
        }                                                                      \
    } while (0)

/* The call has to give an error with this code at this column. */
#define CHECK_ERROR(call, expected, place)                                     \
    do {                                                                       \
        const RoupParseResult *failed = (call);                                \
        CHECK(failed->openmp == NULL && failed->openacc == NULL);              \
        CHECK(failed->error != NULL && failed->error->message.length != 0);    \
        CHECK(failed->error->code == (expected));                              \
        CHECK(failed->error->primary.start.column == (place));                 \
        roup_free(failed);                                                     \
    } while (0)

int main(void) {
    const char text[] = "#pragma omp parallel  and no part of the directive";
    const size_t length = strlen("#pragma omp parallel");
    const RoupHostStandard c = ROUP_HOST_STANDARD_C23;
    const RoupSourceForm pragma = ROUP_SOURCE_FORM_PRAGMA;

    /* The length counts, not a zero byte. */
    const RoupParseResult *result =
        roup_parse_openmp(text, length, c, pragma, NULL);
    CHECK(result->error == NULL && result->openacc == NULL);
    CHECK(result->openmp->directive.kind == ROUP_OMP_DIRECTIVE_KIND_PARALLEL);
    CHECK(result->openmp->directive.clauses.count == 0);
    CHECK(result->openmp->directive.clauses.items == NULL);
    CHECK(result->openmp->directive.parameter == NULL);
    CHECK(result->openmp->violation == NULL);
    roup_free(result);
    CHECK_ERROR(roup_parse_openmp(text, strlen(text), c, pragma, NULL),
                ROUP_DIAGNOSTIC_CODE_INVALID_CLAUSE, 23);

    /* Each function has its own dialect. */
    CHECK_ERROR(roup_parse_openacc(text, length, c, pragma, NULL),
                ROUP_DIAGNOSTIC_CODE_INVALID_SENTINEL, 1);
    const char loop[] = "#pragma acc loop seq";
    result = roup_parse_openacc(loop, strlen(loop), c, pragma, NULL);
    CHECK(result->error == NULL && result->openmp == NULL);
    CHECK(result->openacc->directive.kind == ROUP_ACC_DIRECTIVE_KIND_LOOP);
    roup_free(result);

    /* It breaks a rule to use what only newer versions have. */
    const char scope[] = "#pragma omp scope";
    RoupOpenMpVersion version = ROUP_OPEN_MP_VERSION_V5_1;
    result = roup_parse_openmp(scope, strlen(scope), c, pragma, &version);
    CHECK(result->error == NULL && result->openmp->violation == NULL);
    CHECK(result->openmp->compatible_versions.items[0] == version);
    roup_free(result);
    version = ROUP_OPEN_MP_VERSION_V5_0;
    result = roup_parse_openmp(scope, strlen(scope), c, pragma, &version);
    CHECK(result->error == NULL);
    CHECK(result->openmp->directive.kind == ROUP_OMP_DIRECTIVE_KIND_SCOPE);
    CHECK(result->openmp->violation->code ==
          ROUP_DIAGNOSTIC_CODE_NOT_AVAILABLE_IN_VERSION);
    roup_free(result);

    /* A directive that breaks a rule still has its tree. */
    const char shared[] = "#pragma omp target shared(x)";
    result = roup_parse_openmp(shared, strlen(shared), c, pragma, NULL);
    CHECK(result->error == NULL);
    CHECK(result->openmp->directive.clauses.count == 1);
    const RoupDiagnostic *violation = result->openmp->violation;
    CHECK(violation != NULL);
    CHECK(violation->code == ROUP_DIAGNOSTIC_CODE_CLAUSE_NOT_ALLOWED);
    CHECK(violation->primary.start.column == 20);
    roup_free(result);
    const char seq[] = "#pragma acc data copy(x) seq";
    result = roup_parse_openacc(seq, strlen(seq), c, pragma, NULL);
    CHECK(result->error == NULL);
    CHECK(result->openacc->directive.clauses.count == 2);
    CHECK(result->openacc->violation->primary.start.column == 26);
    roup_free(result);

    /* Numbers that are no values of the enums */
    version = (RoupOpenMpVersion)99;
    CHECK_ERROR(roup_parse_openmp(text, length, c, pragma, &version),
                ROUP_DIAGNOSTIC_CODE_INVALID_CONFIGURATION, 1);
    CHECK_ERROR(
        roup_parse_openmp(text, length, (RoupHostStandard)99, pragma, NULL),
        ROUP_DIAGNOSTIC_CODE_INVALID_CONFIGURATION, 1);
    CHECK_ERROR(roup_parse_openmp(text, length, c, (RoupSourceForm)99, NULL),
                ROUP_DIAGNOSTIC_CODE_INVALID_CONFIGURATION, 1);

    /* C has no sentinels. */
    CHECK_ERROR(
        roup_parse_openmp(text, length, c, ROUP_SOURCE_FORM_FORTRAN_FREE, NULL),
        ROUP_DIAGNOSTIC_CODE_INCOMPATIBLE_SOURCE_FORM, 1);

    /* The error stands behind the last correct character. */
    const char latin1[] = "#pragma omp parallel if(\xE4)";
    CHECK_ERROR(roup_parse_openmp(latin1, strlen(latin1), c, pragma, NULL),
                ROUP_DIAGNOSTIC_CODE_INVALID_ENCODING, 25);

    CHECK_ERROR(roup_parse_openmp(NULL, 0, c, pragma, NULL),
                ROUP_DIAGNOSTIC_CODE_INVALID_SENTINEL, 1);
    roup_free(NULL);
    return EXIT_SUCCESS;
}
