/*
 * Reads every directive of the files in tests/corpus through the C API and
 * visits every field of its tree.
 *
 *     corpus [--print] FILE...
 *
 * A file whose name starts with "openacc" holds OpenACC directives, and any
 * other file OpenMP directives. The lines behind a directive tell whether the
 * parser with extensions accepts it (see tests/corpus.rs). With --print the
 * program writes the trees.
 */
#include "roup.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int printing;
static const char *current = "";

static void fail(const char *what) {
    fprintf(stderr, "%s: %s\n", current, what);
    exit(1);
}

static void check(RoupCallResult result, const char *what) {
    if (result.status != ROUP_STATUS_OK)
        fail(what);
}

static void print_indented(int depth, const char *text) {
    if (printing)
        printf("%*s%s", 2 * depth, "", text);
}

/* The fields of a directive's parameter, of a clause and of a node have the
 * same functions with different arguments. */
typedef enum OwnerKind { OWNER_PARAMETER, OWNER_CLAUSE, OWNER_NODE } OwnerKind;

typedef struct Owner {
    OwnerKind kind;
    RoupDirectiveHandle directive;
    size_t clause;
    RoupNodeHandle node;
} Owner;

#define SELECT(owner, name, ...)                                               \
    ((owner)->kind == OWNER_PARAMETER                                          \
         ? roup_directive_parameter_field_##name((owner)->directive,           \
                                                 __VA_ARGS__)                  \
     : (owner)->kind == OWNER_CLAUSE                                           \
         ? roup_clause_field_##name((owner)->directive, (owner)->clause,       \
                                    __VA_ARGS__)                               \
         : roup_node_field_##name((owner)->node, __VA_ARGS__))

static RoupSizeResult field_count(const Owner *owner) {
    switch (owner->kind) {
    case OWNER_PARAMETER:
        return roup_directive_parameter_field_count(owner->directive);
    case OWNER_CLAUSE:
        return roup_clause_field_count(owner->directive, owner->clause);
    case OWNER_NODE:
        break;
    }
    return roup_node_field_count(owner->node);
}

static void *allocate(size_t size) {
    void *memory = malloc(size + 1);
    if (memory == NULL)
        fail("out of memory");
    return memory;
}

static void visit_name(const Owner *owner, size_t field) {
    RoupSizeResult length = SELECT(owner, name_length, field);
    check(length.result, "a field has no name");
    if (length.value == 0)
        fail("a field has an empty name");
    uint8_t *name = allocate(length.value);
    RoupSizeResult copied = SELECT(owner, name_copy, field, name, length.value);
    check(copied.result, "the name of a field can't be read");
    if (copied.value != length.value)
        fail("the name of a field has two lengths");
    if (printing)
        printf("%.*s:", (int)length.value, (const char *)name);
    free(name);
}

static void visit_string(const Owner *owner, size_t field, size_t value) {
    RoupSizeResult length = SELECT(owner, string_length, field, value);
    check(length.result, "a string has no length");
    uint8_t *text = allocate(length.value);
    RoupSizeResult copied =
        SELECT(owner, string_copy, field, value, text, length.value);
    check(copied.result, "a string can't be read");
    if (copied.value != length.value)
        fail("a string has two lengths");
    if (printing)
        printf(" \"%.*s\"", (int)length.value, (const char *)text);
    free(text);
}

static void visit_fields(const Owner *owner, int depth);

static void visit_span(RoupSpan span) {
    if (span.end_byte < span.start_byte || span.start_line == 0 ||
        span.start_column == 0)
        fail("a span is out of order");
    if (printing)
        printf(" %zu:%zu-%zu:%zu", span.start_line, span.start_column,
               span.end_line, span.end_column);
}

static void visit_node(const Owner *owner, size_t field, size_t value,
                       int depth) {
    RoupNodeResult node = SELECT(owner, node, field, value);
    check(node.result, "a node can't be read");
    RoupNodeKindResult kind = roup_node_kind(node.value);
    check(kind.result, "a node has no kind");
    if (printing)
        printf("\n%*snode %u.%u", 2 * depth, "", kind.value.family,
               kind.value.variant);
    RoupU32Result has_span = roup_node_has_span(node.value);
    check(has_span.result, "a node doesn't know whether it has a span");
    if (has_span.value != 0) {
        RoupSpanResult span = roup_node_span(node.value);
        check(span.result, "a node has no span");
        visit_span(span.value);
    }
    Owner child = {OWNER_NODE, {0, 0}, 0, node.value};
    visit_fields(&child, depth + 1);
    check(roup_node_release(node.value), "a node can't be released");
}

static void visit_fields(const Owner *owner, int depth) {
    RoupSizeResult count = field_count(owner);
    check(count.result, "the fields can't be counted");
    for (size_t field = 0; field < count.value; ++field) {
        RoupFieldInfoResult info = SELECT(owner, info, field);
        check(info.result, "a field can't be described");
        print_indented(0, "\n");
        print_indented(depth, "");
        visit_name(owner, field);
        for (size_t value = 0; value < info.value.count; ++value) {
            switch (info.value.value_kind) {
            case ROUP_FIELD_VALUE_BOOL: {
                RoupU32Result result = SELECT(owner, bool, field, value);
                check(result.result, "a Boolean value can't be read");
                if (result.value > 1)
                    fail("a Boolean value is neither 0 nor 1");
                if (printing)
                    printf(" %s", result.value != 0 ? "true" : "false");
                break;
            }
            case ROUP_FIELD_VALUE_U32:
            case ROUP_FIELD_VALUE_U32_LIST: {
                RoupU32Result result = SELECT(owner, u32, field, value);
                check(result.result, "a number can't be read");
                if (printing)
                    printf(" %u", result.value);
                break;
            }
            case ROUP_FIELD_VALUE_U64: {
                RoupU64Result result = SELECT(owner, u64, field, value);
                check(result.result, "a 64-bit number can't be read");
                if (printing)
                    printf(" %llu", (unsigned long long)result.value);
                break;
            }
            case ROUP_FIELD_VALUE_STRING:
            case ROUP_FIELD_VALUE_STRING_LIST:
                visit_string(owner, field, value);
                break;
            case ROUP_FIELD_VALUE_NODE:
            case ROUP_FIELD_VALUE_NODE_LIST:
                visit_node(owner, field, value, depth + 1);
                break;
            default:
                fail("a field has an unknown kind of value");
            }
        }
    }
}

static void visit_directive(RoupDirectiveHandle directive, int is_standard) {
    RoupDirectiveKindResult kind = roup_directive_kind(directive);
    check(kind.result, "the directive has no kind");
    if (printing)
        printf("  directive %u", kind.value.ordinal);
    RoupSpanResult span = roup_directive_span(directive);
    check(span.result, "the directive has no span");
    visit_span(span.value);
    RoupU64Result versions = roup_directive_compatible_versions(directive);
    check(versions.result, "the directive has no versions");
    if (is_standard && versions.value == 0)
        fail("the directive belongs to no version");

    RoupU32Result has_parameter = roup_directive_has_parameter(directive);
    check(has_parameter.result, "the directive hides its parameter");
    Owner owner = {OWNER_PARAMETER, directive, 0, {0, 0}};
    if (has_parameter.value != 0) {
        RoupParameterKindResult parameter =
            roup_directive_parameter_kind(directive);
        check(parameter.result, "the parameter has no kind");
        if (printing)
            printf("\n    parameter %u", parameter.value.variant);
        visit_fields(&owner, 3);
    }

    RoupSizeResult count = roup_directive_clause_count(directive);
    check(count.result, "the clauses can't be counted");
    owner.kind = OWNER_CLAUSE;
    for (owner.clause = 0; owner.clause < count.value; ++owner.clause) {
        RoupClauseKindResult clause = roup_clause_kind(directive, owner.clause);
        check(clause.result, "a clause has no kind");
        if (printing)
            printf("\n    clause %u", clause.value.ordinal);
        span = roup_clause_span(directive, owner.clause);
        check(span.result, "a clause has no span");
        visit_span(span.value);
        visit_fields(&owner, 3);
    }
    print_indented(0, "\n");
}

static void visit_error(RoupErrorHandle error) {
    RoupU32Result code = roup_error_code(error);
    check(code.result, "the error has no code");
    RoupSizeResult length = roup_error_message_length(error);
    check(length.result, "the error has no message");
    if (length.value == 0)
        fail("the message of the error is empty");
    uint8_t *text = allocate(length.value);
    check(roup_error_message_copy(error, text, length.value).result,
          "the message of the error can't be read");
    if (printing)
        printf("  error %u: %.*s\n", code.value, (int)length.value,
               (const char *)text);
    free(text);
    check(roup_error_release(error), "the error can't be released");
}

static RoupParserHandle create_parser(int is_openacc, const char *heading) {
    RoupParserOptions options = {0};
    options.abi_version = ROUP_ABI_VERSION;
    options.struct_size = (uint32_t)sizeof(options);
    options.dialect = is_openacc ? ROUP_DIALECT_OPENACC : ROUP_DIALECT_OPENMP;
    options.version_policy = ROUP_VERSION_ANY;
    options.flags = is_openacc ? ROUP_PARSER_ACCPARSER_EXTENSIONS
                               : ROUP_PARSER_OMPPARSER_EXTENSIONS;
    if (strcmp(heading, "[C]") == 0) {
        options.host_language = ROUP_HOST_C;
        options.host_standard = ROUP_C_23;
        options.source_form = ROUP_SOURCE_PRAGMA;
    } else if (strcmp(heading, "[C++]") == 0) {
        options.host_language = ROUP_HOST_CPP;
        options.host_standard = ROUP_CPP_23;
        options.source_form = ROUP_SOURCE_PRAGMA;
    } else {
        options.host_language = ROUP_HOST_FORTRAN;
        options.host_standard = ROUP_FORTRAN_2023;
        if (strcmp(heading, "[Fortran, free form]") == 0)
            options.source_form = ROUP_SOURCE_FORTRAN_FREE;
        else if (strcmp(heading, "[Fortran, fixed form]") == 0)
            options.source_form = ROUP_SOURCE_FORTRAN_FIXED;
        else
            fail("unknown heading");
    }
    RoupParserResult parser = roup_parser_create(options);
    check(parser.result, "the parser can't be created");
    return parser.value;
}

static char *read_file(const char *path) {
    FILE *file = fopen(path, "rb");
    if (file == NULL || fseek(file, 0, SEEK_END) != 0)
        fail("the file can't be opened");
    long size = ftell(file);
    if (size < 0 || fseek(file, 0, SEEK_SET) != 0)
        fail("the file has no size");
    char *text = allocate((size_t)size);
    if (fread(text, 1, (size_t)size, file) != (size_t)size)
        fail("the file can't be read");
    text[size] = '\0';
    fclose(file);
    return text;
}

static size_t visit_file(const char *path) {
    const char *slash = strrchr(path, '/');
    const char *name = slash == NULL ? path : slash + 1;
    const int is_openacc = strncmp(name, "openacc", strlen("openacc")) == 0;
    size_t directives = 0;
    int has_parser = 0;
    RoupParserHandle parser = {0, 0};
    current = path;
    char *text = read_file(path);
    for (char *line = strtok(text, "\n"), *next; line != NULL; line = next) {
        /* What the parser makes of the directive */
        int is_accepted = 1, is_standard = 1;
        next = strtok(NULL, "\n");
        for (; next != NULL && strncmp(next, "  ", 2) == 0;
             next = strtok(NULL, "\n")) {
            if (next[2] == '!' || strncmp(next, "  + !", 5) == 0)
                is_accepted = is_standard = 0;
            else if (next[2] == '+')
                is_accepted = 1;
        }
        if (line[0] == '[') {
            if (has_parser)
                check(roup_parser_release(parser),
                      "the parser can't be released");
            parser = create_parser(is_openacc, line);
            has_parser = 1;
            continue;
        }
        if (!has_parser)
            fail("the file starts without a heading");
        ++directives;
        current = line;
        if (printing)
            printf("%s\n", line);
        RoupDirectiveResult directive =
            roup_parse(parser, (const uint8_t *)line, strlen(line));
        if ((directive.result.status == ROUP_STATUS_OK) != is_accepted)
            fail(is_accepted ? "rejected by the C API"
                             : "accepted by the C API");
        if (is_accepted) {
            visit_directive(directive.value, is_standard);
            check(roup_directive_release(directive.value),
                  "the directive can't be released");
        } else {
            visit_error(directive.result.error);
        }
    }
    if (has_parser)
        check(roup_parser_release(parser), "the parser can't be released");
    free(text);
    return directives;
}

int main(int argc, char **argv) {
    int first = 1;
    size_t directives = 0;
    if (argc > 1 && strcmp(argv[1], "--print") == 0) {
        printing = 1;
        first = 2;
    }
    if (first >= argc) {
        fprintf(stderr, "usage: corpus [--print] FILE...\n");
        return 2;
    }
    for (int file = first; file < argc; ++file)
        directives += visit_file(argv[file]);
    if (!printing)
        printf("%zu directives\n", directives);
    return 0;
}
