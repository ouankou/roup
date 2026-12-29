//! A directive with modifiers is written in the order of the specification,
//! and reading the text again gives the same directive.

use roup::api::OpenMpConfig;
use roup::version::{CStandard, FortranStandard, HostLanguageProfile, SourceForm};

const C: HostLanguageProfile = HostLanguageProfile::C(CStandard::C23);
const FORTRAN: HostLanguageProfile = HostLanguageProfile::Fortran(FortranStandard::Fortran2023);

/// What is wrong with the text, if anything.
fn problem(host: HostLanguageProfile, text: &str) -> Option<String> {
    let (form, sentinel) = match host {
        HostLanguageProfile::Fortran(_) => (SourceForm::FortranFree, "!$omp"),
        _ => (SourceForm::Pragma, "#pragma omp"),
    };
    let parser = OpenMpConfig::new(host, form).unwrap().parser();
    let read = |text: &str| parser.parse(&format!("{sentinel} {text}"));
    let parsed = match read(text) {
        Ok(parsed) => parsed,
        Err(error) => return Some(format!("{text}: {error}")),
    };
    let written = parsed.directive().to_string();
    if written != text {
        return Some(format!("{text}: written as {written}"));
    }
    let again = read(&written).unwrap();
    (again.directive() != parsed.directive()).then(|| format!("{text}: another directive"))
}

fn assert_no_problems<'a>(texts: impl IntoIterator<Item = (HostLanguageProfile, &'a str)>) {
    let problems: Vec<_> = texts
        .into_iter()
        .filter_map(|(host, text)| problem(host, text))
        .collect();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_named_construct_comes_first_among_the_modifiers() {
    assert_no_problems(
        [
            "parallel reduction(parallel, +: sum)",
            "parallel for reduction(for, inscan, +: sum)",
            "parallel for reduction(for, default, +: sum)",
            "taskloop in_reduction(taskloop, +: sum)",
            "taskgroup task_reduction(taskgroup, +: sum)",
            "parallel for lastprivate(for, conditional: x)",
            "parallel for lastprivate(for: x)",
            "target firstprivate(target, saved: x)",
            "target firstprivate(target: x)",
            "parallel private(parallel: x)",
            "parallel shared(parallel: x)",
            "parallel num_threads(parallel, strict: 4)",
            "parallel num_threads(parallel: 4, 2)",
            "parallel for if(parallel: x)",
            "parallel for collapse(for: 2)",
            "parallel for ordered(for: 2)",
            "parallel for schedule(for: dynamic, 4)",
            "parallel for schedule(for, nonmonotonic: dynamic, 4)",
            "parallel for simd schedule(simd: static)",
            "parallel for simd schedule(for, simd: static)",
            "parallel for order(for, reproducible: concurrent)",
            "target map(target, always, tofrom: x)",
            "target map(target, mapper(m), to: x[0:n])",
            "target map(target: x)",
            "target depend(target, in: x)",
            "target device(target, ancestor: 1)",
            "target device(target: 1)",
            "target allocate(target, allocator(a), align(8): x) private(x)",
            "target uses_allocators(target, traits(t): a)",
        "target uses_allocators(target, memspace(omp_default_mem_space), traits(t): a; traits(u): b)",
        "target uses_allocators(target: a(t), b)",
            "teams num_teams(teams, 2: 4)",
            "taskloop grainsize(taskloop, strict: 4)",
            "taskloop num_tasks(taskloop, strict: 4)",
            "task affinity(task, iterator(i=0:n): x[i])",
            "task depend(task, iterator(i=0:n), in: x[i])",
            "teams distribute dist_schedule(distribute: static, 4)",
            "target update to(target update, present: x)",
            "target update from(target update, mapper(m): x)",
            "tile sizes(tile: 4) apply(tile, grid: unroll)",
            "interop init(interop, target: object)",
            "atomic memscope(atomic: device) read",
        "target nowait(target: asynchronous)",
        "target nowait(target:)",
        "task untied(task:)",
        "task mergeable(task:)",
        "taskloop nogroup(taskloop:)",
        "atomic seq_cst(atomic:) read",
        "atomic capture(atomic:)",
        ]
        .map(|text| (C, text)),
    );
}

#[test]
fn some_clauses_have_their_modifiers_behind_the_arguments() {
    assert_no_problems(
        [
            "target default(private: scalar)",
            "target default(private: scalar, target)",
            "target default(none: target)",
            "target defaultmap(tofrom: scalar)",
            "target defaultmap(tofrom: scalar, target)",
            "target defaultmap(none: target)",
            "parallel for simd aligned(p: 64)",
            "parallel for simd aligned(p: 64, simd)",
            "parallel for simd aligned(p, q: simd)",
            "parallel for simd linear(x: step(2))",
            "parallel for simd linear(x: val, step(2))",
            "parallel for simd linear(x: val, step(2), simd)",
            "parallel for simd linear(x, y: 2)",
            "parallel for simd linear(x: 2, simd)",
            "parallel for simd linear(x: simd)",
        ]
        .map(|text| (C, text)),
    );
    assert_no_problems([(FORTRAN, "target default(private: allocatable, target)")]);
}
