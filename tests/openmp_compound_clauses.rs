//! Clauses on compound constructs (OpenMP 6.0, chapter 19) and on paired end
//! directives.

use roup::api::{OpenMpConfig, ParsedOpenMpDirective};
use roup::diagnostic::{Diagnostic, DiagnosticCode};
use roup::version::{CStandard, FortranStandard, HostLanguageProfile, OpenMpVersion, SourceForm};

fn parse(version: OpenMpVersion, source: &str) -> Result<ParsedOpenMpDirective, Diagnostic> {
    let (language, form) = if source.starts_with('#') {
        (HostLanguageProfile::C(CStandard::C23), SourceForm::Pragma)
    } else {
        (
            HostLanguageProfile::Fortran(FortranStandard::Fortran2023),
            SourceForm::FortranFree,
        )
    };
    OpenMpConfig::exact(version, language, form)
        .expect("valid profile")
        .parser()
        .parse(source)
}

fn assert_code(version: OpenMpVersion, source: &str, code: DiagnosticCode) {
    match parse(version, source) {
        Ok(_) => panic!("OpenMP {version} accepted {source:?}"),
        Err(error) => assert_eq!(error.code(), code, "{source:?}: {error}"),
    }
}

#[test]
fn a_clause_needs_one_leaf_construct_that_permits_it() {
    for source in [
        "#pragma omp parallel sections lastprivate(x)",
        "#pragma omp parallel single copyprivate(x)",
        "#pragma omp target simd collapse(2)",
        "#pragma omp target teams loop nowait bind(teams)",
        "#pragma omp target parallel for simd device(1) num_threads(4) schedule(static) safelen(8)",
        "#pragma omp target teams distribute parallel for dist_schedule(static) thread_limit(2)",
        "#pragma omp parallel masked taskloop simd filter(1) grainsize(4) simdlen(4)",
        "#pragma omp begin declare variant match(device={kind(host)})",
    ] {
        parse(OpenMpVersion::V6_0, source)
            .unwrap_or_else(|error| panic!("rejected {source:?}: {error}"));
    }

    for source in [
        "#pragma omp target simd num_threads(4)",
        "#pragma omp parallel masked lastprivate(x)",
        "#pragma omp teams distribute parallel for nogroup",
        "#pragma omp teams distribute nowait",
        "#pragma omp taskloop depend(in: x)",
        "#pragma omp declare simd private(x)",
        "#pragma omp begin declare target enter(x)",
        "#pragma omp taskwait if(x)",
        // Permitted by `for`, but not together with `distribute`
        "#pragma omp distribute parallel for ordered",
    ] {
        assert_code(
            OpenMpVersion::V6_0,
            source,
            DiagnosticCode::ClauseNotAllowed,
        );
    }
}

#[test]
fn openmp_6_lifts_restrictions_of_compound_constructs() {
    for source in [
        "#pragma omp parallel for nowait",
        "#pragma omp parallel sections nowait",
        "#pragma omp teams distribute parallel for nowait",
        "#pragma omp parallel masked taskloop in_reduction(+: x)",
        "#pragma omp target parallel copyin(x)",
        "#pragma omp target data map(x) nowait",
    ] {
        assert_code(
            OpenMpVersion::V5_2,
            source,
            DiagnosticCode::NotAvailableInVersion,
        );
        parse(OpenMpVersion::V6_0, source)
            .unwrap_or_else(|error| panic!("rejected {source:?}: {error}"));
    }
    // The clause applies to the target construct.
    parse(
        OpenMpVersion::V4_5,
        "#pragma omp target parallel for nowait",
    )
    .expect("a target construct permits the clause");
}

#[test]
fn end_directives_permit_the_end_clauses_of_their_construct() {
    for (version, source) in [
        (OpenMpVersion::V4_5, "!$omp end do nowait"),
        (OpenMpVersion::V4_5, "!$omp end single copyprivate(x)"),
        (OpenMpVersion::V5_2, "!$omp do nowait"),
        (OpenMpVersion::V5_2, "!$omp single copyprivate(x)"),
        (OpenMpVersion::V5_2, "!$omp end target nowait"),
        (OpenMpVersion::V5_2, "!$omp end dispatch nowait"),
        (OpenMpVersion::V6_0, "!$omp end parallel do nowait"),
    ] {
        parse(version, source).unwrap_or_else(|error| panic!("rejected {source:?}: {error}"));
    }
    for (version, source) in [
        (OpenMpVersion::V5_1, "!$omp do nowait"),
        (OpenMpVersion::V5_1, "!$omp single copyprivate(x)"),
        (OpenMpVersion::V5_1, "!$omp end target nowait"),
        (OpenMpVersion::V5_2, "!$omp end parallel do nowait"),
    ] {
        assert_code(version, source, DiagnosticCode::NotAvailableInVersion);
    }
    for source in [
        "!$omp end parallel nowait",
        "!$omp end sections copyprivate(x)",
        "!$omp end do schedule(static)",
    ] {
        assert_code(
            OpenMpVersion::V6_0,
            source,
            DiagnosticCode::ClauseNotAllowed,
        );
    }
}

#[test]
fn only_a_nonmonotonic_schedule_conflicts_with_ordered() {
    for source in [
        "#pragma omp for ordered schedule(runtime)",
        "#pragma omp for ordered schedule(auto)",
        "#pragma omp for ordered schedule(monotonic: dynamic, 4)",
    ] {
        parse(OpenMpVersion::V6_0, source)
            .unwrap_or_else(|error| panic!("rejected {source:?}: {error}"));
    }
    assert_code(
        OpenMpVersion::V6_0,
        "#pragma omp for ordered schedule(nonmonotonic: dynamic)",
        DiagnosticCode::ConflictingClauses,
    );
}

#[test]
fn each_implementation_defined_requirement_is_a_clause_of_its_own() {
    parse(
        OpenMpVersion::V5_1,
        "#pragma omp requires ext_first ext_second",
    )
    .expect("two requirements");
    assert_code(
        OpenMpVersion::V5_1,
        "#pragma omp requires ext_first ext_first",
        DiagnosticCode::DuplicateClause,
    );
    // They have no argument.
    assert_code(
        OpenMpVersion::V5_1,
        "#pragma omp requires ext_first(1)",
        DiagnosticCode::InvalidClause,
    );
}
