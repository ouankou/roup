use roup::api::{OpenMpConfig, OpenMpParser};
use roup::ast::{OmpClauseKind, OmpDirectiveKind, OmpReductionIdentifier};
use roup::ir::{ClauseItem, OmpClausePayload, ScheduleKind};
use roup::version::{CStandard, HostLanguageProfile, SourceForm};

fn parser() -> OpenMpParser {
    OpenMpConfig::new(HostLanguageProfile::C(CStandard::C23), SourceForm::Pragma)
        .unwrap()
        .parser()
}

fn item_name(item: &ClauseItem) -> String {
    match item {
        ClauseItem::Identifier(identifier) => identifier.to_string(),
        ClauseItem::Variable(variable) => variable.to_string(),
        ClauseItem::FortranCommonBlock(name) => name.to_string(),
        ClauseItem::Expression(expression) => expression.to_string(),
    }
}

#[test]
fn for_iteration_clauses_have_semantic_payloads() {
    let parsed = parser()
        .parse("#pragma omp for schedule(guided,16) ordered(2) private(i, j)")
        .expect("valid for directive");
    let directive = parsed.directive();

    assert_eq!(directive.kind(), OmpDirectiveKind::For);
    assert_eq!(
        directive
            .clauses()
            .iter()
            .map(|clause| clause.kind())
            .collect::<Vec<_>>(),
        [
            OmpClauseKind::Schedule,
            OmpClauseKind::Ordered,
            OmpClauseKind::Private,
        ]
    );

    let OmpClausePayload::Schedule {
        kind,
        modifiers,
        chunk_size,
    } = directive.clauses()[0].payload()
    else {
        panic!("expected schedule payload");
    };
    assert_eq!(*kind, ScheduleKind::Guided);
    assert!(modifiers.is_empty());
    assert_eq!(
        chunk_size.as_ref().map(ToString::to_string).as_deref(),
        Some("16")
    );

    let OmpClausePayload::Ordered { n } = directive.clauses()[1].payload() else {
        panic!("expected ordered payload");
    };
    assert_eq!(n.as_ref().map(ToString::to_string).as_deref(), Some("2"));

    let OmpClausePayload::Private { items } = directive.clauses()[2].payload() else {
        panic!("expected private payload");
    };
    assert_eq!(items.iter().map(item_name).collect::<Vec<_>>(), ["i", "j"]);
}

#[test]
fn for_simd_vector_and_reduction_clauses_are_typed() {
    let parsed = parser()
        .parse("#pragma omp for simd linear(x:2) safelen(8) simdlen(4) reduction(-:diff)")
        .expect("valid for simd directive");
    let directive = parsed.directive();

    assert_eq!(directive.kind(), OmpDirectiveKind::ForSimd);
    let OmpClausePayload::Linear {
        modifier,
        items,
        step,
        ..
    } = directive.clauses()[0].payload()
    else {
        panic!("expected linear payload");
    };
    assert!(modifier.is_none());
    assert_eq!(items.iter().map(item_name).collect::<Vec<_>>(), ["x"]);
    assert_eq!(step.as_ref().map(ToString::to_string).as_deref(), Some("2"));

    let OmpClausePayload::Safelen { length } = directive.clauses()[1].payload() else {
        panic!("expected safelen payload");
    };
    assert_eq!(length.to_string(), "8");
    let OmpClausePayload::Simdlen { length } = directive.clauses()[2].payload() else {
        panic!("expected simdlen payload");
    };
    assert_eq!(length.to_string(), "4");

    let OmpClausePayload::Reduction {
        operator, items, ..
    } = directive.clauses()[3].payload()
    else {
        panic!("expected reduction payload");
    };
    assert_eq!(operator, &OmpReductionIdentifier::Subtract);
    assert_eq!(items.iter().map(item_name).collect::<Vec<_>>(), ["diff"]);
}

#[test]
fn bare_ordered_and_nowait_are_distinct_typed_payloads() {
    let parsed = parser()
        .parse("#pragma omp for ordered nowait")
        .expect("valid bare clauses");
    let clauses = parsed.directive().clauses();

    assert!(matches!(
        clauses[0].payload(),
        OmpClausePayload::Ordered { n: None }
    ));
    assert_eq!(
        clauses[1].payload(),
        &OmpClausePayload::Nowait {
            do_not_synchronize: None,
        }
    );
}
