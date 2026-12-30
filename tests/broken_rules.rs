//! Directives that break a rule of the specification keep their trees.

use roup::api::{OpenAccConfig, OpenAccParser, OpenMpConfig, ParsedOpenMpDirective};
use roup::ast::{OmpClauseKind, OmpDirectiveParameter};
use roup::diagnostic::DiagnosticCode;
use roup::ir::OmpClausePayload;
use roup::version::{
    CStandard, CppStandard, HostLanguageProfile, OpenAccVersion, OpenMpVersion, SourceForm,
    VersionSet,
};

const C: HostLanguageProfile = HostLanguageProfile::C(CStandard::C23);
const CPP: HostLanguageProfile = HostLanguageProfile::Cpp(CppStandard::Cpp23);

/// Reads the directive, which breaks a rule in this part of the source.
fn broken(
    host: HostLanguageProfile,
    source: &str,
    code: DiagnosticCode,
    part: &str,
) -> ParsedOpenMpDirective {
    let parser = OpenMpConfig::new(host, SourceForm::Pragma)
        .expect("valid configuration")
        .parser();
    let parsed = parser
        .parse_leniently(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    let violation = parsed
        .violation()
        .unwrap_or_else(|| panic!("{source} breaks no rule"));
    assert_eq!(violation.code(), code, "{source}: {violation}");
    assert_eq!(violation.primary_span().slice(source), Ok(part), "{source}");
    assert_eq!(parser.parse(source).as_ref().err(), Some(violation));
    parsed
}

fn valid(host: HostLanguageProfile, source: &str) -> ParsedOpenMpDirective {
    OpenMpConfig::new(host, SourceForm::Pragma)
        .expect("valid configuration")
        .parser()
        .parse(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"))
}

#[test]
fn storage_directives_have_whole_variables() {
    for (directive, item) in [
        ("allocate", "object.member"),
        ("allocate", "array[0]"),
        ("threadprivate", "array[0:2]"),
        ("groupprivate", "object.member"),
    ] {
        let source = format!("#pragma omp {directive}(first, {item})");
        let parsed = broken(C, &source, DiagnosticCode::InvalidLocator, item);
        let Some(
            OmpDirectiveParameter::AllocateList(items)
            | OmpDirectiveParameter::ThreadprivateList(items)
            | OmpDirectiveParameter::GroupprivateList(items),
        ) = parsed.directive().parameter()
        else {
            panic!("{source} has a list");
        };
        assert_eq!(items[1].to_string(), item);
    }
}

#[test]
fn predefined_allocators_have_their_traits() {
    for argument in [
        "omp_default_mem_alloc(traits)",
        "traits(traits): omp_default_mem_alloc",
        "memspace(omp_default_mem_space): omp_cgroup_mem_alloc",
    ] {
        let source = format!("#pragma omp target uses_allocators({argument})");
        let code = DiagnosticCode::InvalidModifier;
        let parsed = broken(C, &source, code, "uses_allocators");
        let OmpClausePayload::UsesAllocators { allocators } =
            parsed.directive().clauses()[0].payload()
        else {
            panic!("{source} has allocators");
        };
        assert!(allocators[0].traits().is_some() || allocators[0].memspace().is_some());
    }
}

#[test]
fn c_has_no_references_for_need_device_addr() {
    let source = "#pragma omp declare variant(fast) match(construct={dispatch}) adjust_args(need_device_addr: x)";
    let parsed = broken(C, source, DiagnosticCode::InvalidClause, "adjust_args");
    assert_eq!(parsed.directive().clauses().len(), 2);
    assert!(parsed.compatible_versions().is_empty());
    assert!(!valid(CPP, source).compatible_versions().is_empty());
}

#[test]
fn the_list_of_flush_can_stand_behind_the_memory_order() {
    for (host, items) in [
        (C, "first, second"),
        (C, "array[i < n], second"),
        (CPP, "limits<int, 3>::value, second"),
    ] {
        let source = format!("#pragma omp flush acq_rel ({items})");
        let parsed = broken(host, &source, DiagnosticCode::ConflictingClauses, &source);
        let directive = parsed.directive();
        assert!(matches!(
            directive.parameter(),
            Some(OmpDirectiveParameter::FlushList(items)) if items.len() == 2
        ));
        assert!(matches!(
            directive.clauses()[0].payload(),
            OmpClausePayload::MemoryOrder {
                use_semantics: None,
                ..
            }
        ));
    }

    // Other clauses keep their arguments.
    let source = "#pragma omp flush private(first, second)";
    let parsed = broken(C, source, DiagnosticCode::ClauseNotAllowed, "private");
    assert_eq!(parsed.directive().parameter(), None);

    // One item is the argument that the clause has since OpenMP 6.0.
    for argument in ["enabled", "limits<int, 3>::value", "choose(a, b)"] {
        let parsed = valid(CPP, &format!("#pragma omp flush acq_rel({argument})"));
        let directive = parsed.directive();
        assert_eq!(directive.parameter(), None);
        assert_eq!(directive.clauses()[0].kind(), OmpClauseKind::AcqRel);
        assert!(matches!(
            directive.clauses()[0].payload(),
            OmpClausePayload::MemoryOrder {
                use_semantics: Some(value),
                ..
            } if value.to_string() == argument
        ));
    }
}

#[test]
fn only_declare_simd_has_this_as_an_argument() {
    for clause in [
        "uniform(this)",
        "linear(this: 1)",
        "linear(this: val, step(2))",
        "aligned(this: 64)",
    ] {
        let source = format!("#pragma omp declare simd {clause}");
        let parsed = valid(CPP, &source);
        let clause = &parsed.directive().clauses()[0];
        let (OmpClausePayload::Uniform { parameters: items }
        | OmpClausePayload::Linear { items, .. }
        | OmpClausePayload::Aligned { items, .. }) = clause.payload()
        else {
            panic!("{source} has a list");
        };
        assert_eq!(items[0].to_string(), "this");
    }
    let parser = OpenMpConfig::new(CPP, SourceForm::Pragma)
        .expect("valid configuration")
        .parser();
    for source in [
        "#pragma omp declare simd uniform(*this)",
        "#pragma omp simd linear(this: 1)",
        "#pragma omp simd aligned(this: 64)",
        "#pragma omp simd private(this)",
    ] {
        parser.parse_leniently(source).expect_err(source);
    }
}

#[test]
fn the_simd_trait_has_the_clauses_of_declare_simd() {
    let source = |properties: &str| {
        format!("#pragma omp declare variant(fast) match(construct={{simd({properties})}})")
    };
    for properties in [
        "simdlen(8), inbranch",
        "notinbranch uniform(this) linear(x: 1)",
        "aligned(x: 64), linear(ref(x))",
    ] {
        valid(CPP, &source(properties));
    }
    for (properties, code, part) in [
        ("private(x)", DiagnosticCode::ClauseNotAllowed, "private"),
        (
            "inbranch, notinbranch",
            DiagnosticCode::ConflictingClauses,
            "simd",
        ),
    ] {
        broken(CPP, &source(properties), code, part);
    }
}

#[test]
fn a_variant_is_no_metadirective() {
    for (clause, code, part) in [
        (
            "when(user={condition(n > 1)}: metadirective otherwise(parallel))",
            DiagnosticCode::InvalidClause,
            "metadirective",
        ),
        (
            "otherwise(begin declare variant match(user={condition(1)}))",
            DiagnosticCode::InvalidClause,
            "begin declare variant",
        ),
        (
            "when(construct={simd(simdlen(4))}: parallel)",
            DiagnosticCode::InvalidClause,
            "simd",
        ),
    ] {
        broken(
            C,
            &format!("#pragma omp metadirective {clause}"),
            code,
            part,
        );
    }
    valid(
        C,
        "#pragma omp metadirective when(construct={simd}: nothing) otherwise(parallel)",
    );
}

#[test]
fn cancel_has_one_construct() {
    let versions = |source: &str| valid(C, source).compatible_versions();
    let since = VersionSet::since;
    assert_eq!(
        versions("#pragma omp cancel parallel, if(x)"),
        since(OpenMpVersion::V4_0)
    );
    // Since OpenMP 6.0, it can be anywhere and have an argument.
    for source in [
        "#pragma omp cancel if(x) parallel",
        "#pragma omp cancel parallel(true)",
        "#pragma omp cancellation point taskgroup(0)",
    ] {
        assert_eq!(versions(source), since(OpenMpVersion::V6_0), "{source}");
    }
    for (clauses, code, part) in [
        (
            "if(x)",
            DiagnosticCode::MissingRequiredClause,
            "#pragma omp cancel if(x)",
        ),
        (
            "parallel sections",
            DiagnosticCode::ConflictingClauses,
            "#pragma omp cancel parallel sections",
        ),
        (
            "parallel parallel",
            DiagnosticCode::DuplicateClause,
            "parallel",
        ),
        ("simd", DiagnosticCode::ClauseNotAllowed, "simd"),
        ("do", DiagnosticCode::InvalidClause, "do"),
    ] {
        broken(C, &format!("#pragma omp cancel {clauses}"), code, part);
    }
}

#[test]
fn a_superfluous_openacc_clause_is_reported_at_its_position() {
    let parser = OpenAccConfig::new(C, SourceForm::Pragma)
        .expect("valid configuration")
        .parser();
    for (code, before, clause, after) in [
        (
            DiagnosticCode::DuplicateClause,
            "parallel default(none) ",
            "default",
            "(present)",
        ),
        (
            DiagnosticCode::DuplicateClause,
            "data copy(a) if(first) ",
            "if",
            "(second)",
        ),
        (
            DiagnosticCode::ConflictingClauses,
            "atomic read ",
            "write",
            "",
        ),
        (
            DiagnosticCode::ConflictingClauses,
            "routine gang ",
            "seq",
            " device_type(host) vector",
        ),
        (
            DiagnosticCode::ConflictingClauses,
            "routine gang device_type(host) ",
            "vector",
            "",
        ),
        (
            DiagnosticCode::ConflictingClauses,
            "routine device_type(host) gang device_type(nvidia) seq ",
            "vector",
            "",
        ),
    ] {
        broken_openacc(&parser, before, clause, after, code);
    }
}

/// Reads the directive, whose clause between the two parts breaks a rule.
fn broken_openacc(
    parser: &OpenAccParser,
    before: &str,
    clause: &str,
    after: &str,
    code: DiagnosticCode,
) {
    let start = format!("#pragma acc {before}");
    let source = format!("{start}{clause}{after}");
    let parsed = parser
        .parse_leniently(&source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    let violation = parsed
        .violation()
        .unwrap_or_else(|| panic!("{source} breaks no rule"));
    assert_eq!(violation.code(), code, "{source}: {violation}");
    let span = violation.primary_span();
    assert_eq!(span.slice(&source), Ok(clause), "{source}");
    assert_eq!(span.start().byte_offset(), start.len(), "{source}");
}

fn openacc(version: OpenAccVersion) -> OpenAccParser {
    OpenAccConfig::exact(version, C, SourceForm::Pragma)
        .expect("valid configuration")
        .parser()
}

#[test]
fn openacc_clauses_can_exclude_each_other() {
    use DiagnosticCode::{ConflictingClauses, DuplicateClause, InvalidClause, InvalidModifier};
    use OpenAccVersion::V3_4;

    for (code, before, clause, after) in [
        (
            ConflictingClauses,
            "loop reduction(+: a) ",
            "gang",
            "(dim: 2)",
        ),
        (InvalidClause, "parallel loop ", "gang", "(4)"),
        (
            InvalidClause,
            "parallel loop gang device_type(host) ",
            "gang",
            "(4)",
        ),
        (InvalidClause, "parallel loop ", "worker", "(num: 4)"),
        (InvalidClause, "serial loop ", "vector", "(length: 4)"),
        (InvalidClause, "kernels loop ", "gang", "(dim: 1)"),
        (
            ConflictingClauses,
            "kernels loop num_gangs(2) ",
            "gang",
            "(4)",
        ),
        (
            ConflictingClauses,
            "kernels loop ",
            "vector",
            "(4) vector_length(8)",
        ),
        (
            ConflictingClauses,
            "parallel ",
            "num_gangs",
            "(2, 3) reduction(+: a)",
        ),
        (
            ConflictingClauses,
            "parallel loop gang reduction(+: a) ",
            "num_gangs",
            "(2, 3)",
        ),
        (DuplicateClause, "set device_num(1) ", "device_num", "(2)"),
        (InvalidModifier, "enter data ", "copyin", "(capture: a)"),
        (InvalidModifier, "declare ", "create", "(capture: a)"),
        (InvalidModifier, "exit data ", "copyout", "(zero: a)"),
    ] {
        broken_openacc(&openacc(V3_4), before, clause, after, code);
    }

    for source in [
        "loop gang device_type(host) gang(static: 4)",
        "loop device_type(host) seq device_type(nvidia) gang",
        "loop gang(dim: 1) reduction(+: a)",
        "loop gang(4) worker(num: 4) vector(length: 4)",
        "parallel loop gang(dim: 2, static: *) worker vector",
        "kernels loop num_workers(2) gang(4)",
        "kernels loop num_gangs(2) device_type(host) gang(static: *)",
        "parallel num_gangs(2) reduction(+: a)",
        "parallel loop num_gangs(2, 3) reduction(+: a)",
        "set device_num(1) default_async(2)",
        "enter data create(zero: a)",
        "data copyin(capture: a) copyout(zero: b)",
        "parallel loop copy(capture: a)",
    ] {
        let source = format!("#pragma acc {source}");
        if let Err(error) = openacc(V3_4).parse(&source) {
            panic!("{source}: {error}");
        }
    }
}
