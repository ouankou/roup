use roup::api::{OpenMpConfig, OpenMpParser};
use roup::ast::OmpReductionIdentifier;
use roup::ir::{ClauseItem, OmpClausePayload, ReductionModifier};
use roup::version::{CStandard, CppStandard, FortranStandard, HostLanguageProfile, SourceForm};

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
    }
}

#[test]
fn reduction_modifiers_operators_and_items_are_typed() {
    let parsed = parser()
        .parse(
            "#pragma omp parallel for reduction(task,inscan,+:total) reduction(^:checksum) reduction(&&:all_true)",
        )
        .expect("valid reductions");
    let clauses = parsed.directive().clauses();

    let expected = [
        (
            vec![ReductionModifier::Task, ReductionModifier::Inscan],
            OmpReductionIdentifier::Add,
            "total",
        ),
        (vec![], OmpReductionIdentifier::BitwiseXor, "checksum"),
        (vec![], OmpReductionIdentifier::LogicalAnd, "all_true"),
    ];

    for (clause, (expected_modifiers, expected_operator, expected_item)) in
        clauses.iter().zip(expected)
    {
        let OmpClausePayload::Reduction {
            modifiers,
            operator,
            items,
            ..
        } = clause.payload()
        else {
            panic!("reduction clause must have a reduction payload");
        };
        assert_eq!(modifiers, &expected_modifiers);
        assert_eq!(operator, &expected_operator);
        assert_eq!(
            items.iter().map(item_name).collect::<Vec<_>>(),
            [expected_item]
        );
    }
}

#[test]
fn user_defined_reduction_identifiers_are_validated_identifiers() {
    let parsed = parser()
        .parse(
            "#pragma omp parallel reduction(user_addition:accumulator) reduction(task,custom_reducer:list)",
        )
        .expect("valid user-defined reductions");
    let clauses = parsed.directive().clauses();

    for (index, (expected_operator, expected_item)) in
        [("user_addition", "accumulator"), ("custom_reducer", "list")]
            .into_iter()
            .enumerate()
    {
        let OmpClausePayload::Reduction {
            operator, items, ..
        } = clauses[index].payload()
        else {
            panic!("expected reduction payload");
        };
        assert!(matches!(
            operator,
            OmpReductionIdentifier::Name(identifier)
                if identifier.to_string() == expected_operator
        ));
        assert_eq!(
            items.iter().map(item_name).collect::<Vec<_>>(),
            [expected_item]
        );
    }
}

#[test]
fn malformed_reduction_grammar_is_never_carried_as_raw_text() {
    for source in [
        "#pragma omp parallel reduction(+:)",
        "#pragma omp parallel reduction(bogus,+:x)",
        "#pragma omp parallel reduction(+ x)",
        "#pragma omp parallel reduction(user-name:x)",
    ] {
        assert!(parser().parse(source).is_err(), "{source} must be rejected");
    }
}

#[test]
fn max_and_min_are_predefined_in_every_language() {
    let operator = |profile, form, source: &str| {
        let parsed = OpenMpConfig::new(profile, form)
            .unwrap()
            .parser()
            .parse(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        let OmpClausePayload::Reduction { operator, .. } =
            parsed.directive().clauses()[0].payload()
        else {
            panic!("{source}: no reduction");
        };
        operator.clone()
    };
    let c = HostLanguageProfile::C(CStandard::C23);
    let cpp = HostLanguageProfile::Cpp(CppStandard::Cpp23);
    let fortran = HostLanguageProfile::Fortran(FortranStandard::Fortran2023);
    for (profile, form, start) in [
        (c, SourceForm::Pragma, "#pragma omp"),
        (cpp, SourceForm::Pragma, "#pragma omp"),
        (fortran, SourceForm::FortranFree, "!$omp"),
    ] {
        let max = operator(
            profile,
            form,
            &format!("{start} parallel reduction(max : x)"),
        );
        assert_eq!(max, OmpReductionIdentifier::Max);
        let min = operator(
            profile,
            form,
            &format!("{start} parallel reduction(min : x)"),
        );
        assert_eq!(min, OmpReductionIdentifier::Min);
    }
    for name in ["::max", "std::max", "max<int>", "maximum"] {
        let source = format!("#pragma omp parallel reduction({name} : x)");
        assert!(
            matches!(
                operator(cpp, SourceForm::Pragma, &source),
                OmpReductionIdentifier::Name(_)
            ),
            "{source}"
        );
    }
}
