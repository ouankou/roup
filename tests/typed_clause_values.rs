use roup::api::{OpenAccConfig, OpenMpConfig};
use roup::ast::{
    AccClauseKind, AccClausePayload, AccGangArgument, AccSizeExpression, OmpClauseKind,
    OmpSelectorDeviceTrait, OmpSelectorEntry,
};
use roup::diagnostic::DiagnosticCode;
use roup::host::{BinaryOp, ExprKind, MemberAccess, TypeOrExpression, UnaryOp};
use roup::ir::{
    Expression, OmpArrayShapingSubscript, OmpClausePayload, OmpDependence, OmpDistDataPolicyKind,
    OmpLocator, OriginalSharing, ReductionModifier,
};
use roup::validation::{
    AccClauseSite, AccExpressionSite, IntegerEvaluation, OmpClauseSite, OmpExpressionSite,
    SemanticFacts,
};
use roup::version::{
    CStandard, CppStandard, FortranStandard, HostLanguageProfile, OpenAccVersion, OpenMpVersion,
    SourceForm,
};

fn c() -> roup::api::OpenMpParser {
    OpenMpConfig::new(HostLanguageProfile::C(CStandard::C23), SourceForm::Pragma)
        .expect("valid C parser configuration")
        .parser()
}

fn cpp() -> roup::api::OpenMpParser {
    OpenMpConfig::new(
        HostLanguageProfile::Cpp(CppStandard::Cpp23),
        SourceForm::Pragma,
    )
    .expect("valid C++ parser configuration")
    .parser()
}

fn assert_cpp_this_member(expression: &Expression, expected_member: &str) {
    let ExprKind::Member {
        base,
        access,
        member,
    } = &expression.ast().kind
    else {
        panic!("expected a typed C++ member expression");
    };
    assert_eq!(*access, MemberAccess::Arrow);
    assert_eq!(member.to_string(), expected_member);
    assert!(matches!(base.kind, ExprKind::This));
}

fn fortran() -> roup::api::OpenMpParser {
    OpenMpConfig::new(
        HostLanguageProfile::Fortran(FortranStandard::Fortran2023),
        SourceForm::FortranFree,
    )
    .expect("valid Fortran parser configuration")
    .parser()
}

fn acc() -> roup::api::OpenAccParser {
    OpenAccConfig::new(HostLanguageProfile::C(CStandard::C23), SourceForm::Pragma)
        .expect("valid OpenACC parser configuration")
        .parser()
}

fn acc_cpp() -> roup::api::OpenAccParser {
    OpenAccConfig::new(
        HostLanguageProfile::Cpp(CppStandard::Cpp23),
        SourceForm::Pragma,
    )
    .expect("valid C++ OpenACC parser configuration")
    .parser()
}

fn c_exact(version: OpenMpVersion) -> roup::api::OpenMpParser {
    OpenMpConfig::exact(
        version,
        HostLanguageProfile::C(CStandard::C23),
        SourceForm::Pragma,
    )
    .expect("valid exact OpenMP configuration")
    .parser()
}

fn acc_exact(version: OpenAccVersion) -> roup::api::OpenAccParser {
    OpenAccConfig::exact(
        version,
        HostLanguageProfile::C(CStandard::C23),
        SourceForm::Pragma,
    )
    .expect("valid exact OpenACC configuration")
    .parser()
}

#[test]
fn semantic_facts_are_required_and_checked() {
    let omp_source = "#pragma omp parallel num_threads(requested_threads)";
    let omp_site = OmpExpressionSite::new(OmpClauseSite::new(OmpClauseKind::NumThreads, 0), 0);
    c().parse(omp_source)
        .expect("parsing without facts is syntax-only");
    assert_eq!(
        c().parse_with_facts(omp_source, &SemanticFacts::new())
            .unwrap_err()
            .code(),
        DiagnosticCode::MissingSemanticFact
    );
    let invalid = SemanticFacts::new().with_positive_integer_expression(omp_site, false);
    assert_eq!(
        c().parse_with_facts(omp_source, &invalid)
            .unwrap_err()
            .code(),
        DiagnosticCode::InvalidExpressionType
    );
    let valid = SemanticFacts::new().with_positive_integer_expression(omp_site, true);
    c().parse_with_facts(omp_source, &valid)
        .expect("valid OpenMP facts are accepted");

    let acc_source = "#pragma acc loop tile(*, tile_width)";
    let acc_site = AccExpressionSite::new(AccClauseSite::new(AccClauseKind::Tile, 0), 1);
    acc()
        .parse(acc_source)
        .expect("parsing without facts is syntax-only");
    assert_eq!(
        acc()
            .parse_with_facts(acc_source, &SemanticFacts::new())
            .unwrap_err()
            .code(),
        DiagnosticCode::MissingSemanticFact
    );
    let valid = SemanticFacts::new()
        .with_acc_integer_evaluation(acc_site, IntegerEvaluation::NonNegative(16));
    acc()
        .parse_with_facts(acc_source, &valid)
        .expect("valid OpenACC facts are accepted");
}

#[test]
fn standard_cpp_scalar_expressions_use_real_this_nodes() {
    for source in [
        "#pragma omp parallel if(this->ready)",
        "#pragma omp parallel num_threads(this->n)",
        "#pragma omp target device(this->device_id)",
        "#pragma omp for schedule(static, this->chunk)",
    ] {
        cpp().parse(source).expect("C++ keywords are expressions");
    }

    let parallel = cpp()
        .parse("#pragma omp parallel if(this->ready) num_threads(this->n)")
        .expect("scalar expressions have C++ keywords");
    let OmpClausePayload::If { condition } = parallel.directive().clauses()[0].payload() else {
        panic!("expected a typed if clause");
    };
    assert_cpp_this_member(condition, "ready");
    let OmpClausePayload::NumThreads { nthreads, .. } = parallel.directive().clauses()[1].payload()
    else {
        panic!("expected a typed num_threads clause");
    };
    let [nthreads] = nthreads.as_slice() else {
        panic!("expected one typed num_threads expression");
    };
    assert_cpp_this_member(nthreads, "n");

    let target = cpp()
        .parse("#pragma omp target device(this->device_id)")
        .expect("device expressions have C++ keywords");
    let OmpClausePayload::Device { device_num, .. } = target.directive().clauses()[0].payload()
    else {
        panic!("expected a typed device clause");
    };
    assert_cpp_this_member(device_num, "device_id");

    let scheduled = cpp()
        .parse("#pragma omp for schedule(static, this->chunk)")
        .expect("schedule chunks have C++ keywords");
    let OmpClausePayload::Schedule {
        chunk_size: Some(chunk_size),
        ..
    } = scheduled.directive().clauses()[0].payload()
    else {
        panic!("expected a typed schedule chunk expression");
    };
    assert_cpp_this_member(chunk_size, "chunk");
}

#[test]
fn openacc_clauses_have_typed_expressions() {
    acc()
        .parse("#pragma acc parallel if(ns::ready)")
        .expect_err("C has no scopes");

    for source in [
        "#pragma acc data copyin(readonly: readonly::m)",
        "#pragma acc data copyout(zero: zero::12)",
        "#pragma acc enter data wait(devnum: devnum::devnum::z: queues: queues::a)",
    ] {
        acc().parse(source).expect_err("C has no qualified names");
    }

    for source in [
        "#pragma acc parallel if(this->ready)",
        "#pragma acc parallel num_gangs(this->gangs)",
        "#pragma acc loop tile(this->tile_size)",
        "#pragma acc loop gang(num: this->gangs)",
    ] {
        acc_cpp()
            .parse(source)
            .expect("C++ keywords are expressions");
    }

    let parallel = acc_cpp()
        .parse("#pragma acc parallel if(this->ready) num_gangs(this->gangs)")
        .expect("OpenACC clauses have C++ keywords");
    let AccClausePayload::Expression {
        value: condition, ..
    } = parallel.directive().clauses()[0].payload()
    else {
        panic!("expected a typed OpenACC if expression");
    };
    assert_cpp_this_member(condition, "ready");
    let AccClausePayload::NumGangs(values) = parallel.directive().clauses()[1].payload() else {
        panic!("expected a typed OpenACC num_gangs expression list");
    };
    let [gangs] = values.as_slice() else {
        panic!("expected one num_gangs expression");
    };
    assert_cpp_this_member(gangs, "gangs");

    let tiled = acc_cpp()
        .parse("#pragma acc loop tile(this->tile_size)")
        .expect("tile sizes have C++ keywords");
    let AccClausePayload::Tile(sizes) = tiled.directive().clauses()[0].payload() else {
        panic!("expected a typed OpenACC tile list");
    };
    let [AccSizeExpression::Expression(size)] = sizes.as_slice() else {
        panic!("expected one typed OpenACC tile expression");
    };
    assert_cpp_this_member(size, "tile_size");

    let gang = acc_cpp()
        .parse("#pragma acc loop gang(num: this->gangs)")
        .expect("gang arguments have C++ keywords");
    let AccClausePayload::Gang(gang) = gang.directive().clauses()[0].payload() else {
        panic!("expected a typed OpenACC gang clause");
    };
    let [AccGangArgument::Num(gangs)] = gang.arguments() else {
        panic!("expected one typed OpenACC gang num expression");
    };
    assert_cpp_this_member(gangs, "gangs");
}

#[test]
fn standard_cpp_selector_expressions_use_typed_keyword_nodes() {
    for source in [
        "#pragma omp metadirective when(implementation={vendor(score(sizeof(int)): llvm)}: parallel)",
        "#pragma omp metadirective when(target_device={device_num(this->dev)}: parallel)",
    ] {
        cpp()
            .parse(source)
            .expect("C++ keywords are expressions in selectors");
    }

    cpp()
        .parse("#pragma omp metadirective when(device={kind(score(1): gpu)}: parallel)")
        .expect_err("only implementation traits have a score");
    let parsed = cpp()
        .parse(
            "#pragma omp metadirective \\\n\
             when(implementation={vendor(score(sizeof(int)): llvm)}: parallel)",
        )
        .expect("a score is an expression");
    let OmpClausePayload::MetadirectiveSelector { selector, .. } =
        parsed.directive().clauses()[0].payload()
    else {
        panic!("expected a typed metadirective selector");
    };
    let OmpSelectorEntry::Implementation { traits } = &selector.entries()[0] else {
        panic!("expected a typed implementation selector");
    };
    let score = traits[0].score().expect("expected a typed selector score");
    assert!(matches!(
        &score.ast().kind,
        ExprKind::Sizeof(TypeOrExpression::Type(_))
    ));

    let target = cpp()
        .parse("#pragma omp metadirective when(target_device={device_num(this->dev)}: parallel)")
        .expect("target_device selectors have C++ keywords");
    let OmpClausePayload::MetadirectiveSelector { selector, .. } =
        target.directive().clauses()[0].payload()
    else {
        panic!("expected a typed target-device selector");
    };
    let OmpSelectorEntry::TargetDevice { traits } = &selector.entries()[0] else {
        panic!("expected a typed target_device selector");
    };
    let OmpSelectorDeviceTrait::DeviceNum(device_num) = &traits[0] else {
        panic!("expected a typed device_num selector expression");
    };
    assert_cpp_this_member(device_num, "dev");
}

#[test]
fn fortran_dist_data_suffix_is_case_insensitive_and_typed() {
    c().parse("#pragma omp target update from(a DIST_DATA(DUPLICATE))")
        .expect_err("C keywords are case-sensitive");

    for (source, name) in [
        ("!$omp target update from(a dist_data(duplicate))", "a"),
        ("!$OMP TARGET UPDATE FROM(a DIST_DATA(DUPLICATE))", "a"),
        (
            "!$omp target update from(a(1:n, 2) dist_data(duplicate))",
            "a(1:n, 2)",
        ),
        (
            "!$omp target update from(t%a(2:) dist_data(duplicate))",
            "t%a(2:)",
        ),
    ] {
        let parsed = fortran()
            .parse(source)
            .expect("Fortran keywords are case-insensitive");
        let OmpClausePayload::From { locators, .. } = parsed.directive().clauses()[0].payload()
        else {
            panic!("expected a typed from clause");
        };
        assert!(matches!(
            locators.as_slice(),
            [OmpLocator::Distributed { base, policies }]
                if base.to_string() == name
                    && policies[0].kind == OmpDistDataPolicyKind::Duplicate
        ));
    }
}

#[test]
fn each_dimension_of_distributed_data_has_a_policy() {
    let parsed = c()
        .parse(
            "#pragma omp target map(to: a[0:n][0:m][0:k] dist_data(block(n / 2), CYCLIC(3), duplicate), b)",
        )
        .expect("policies with sizes");
    let OmpClausePayload::Map { locators, .. } = parsed.directive().clauses()[0].payload() else {
        panic!("expected a typed map clause");
    };
    let [
        OmpLocator::Distributed { policies, .. },
        OmpLocator::LValue(_),
    ] = locators.as_slice()
    else {
        panic!("expected distributed data and a variable: {locators:?}");
    };
    let policies = policies
        .iter()
        .map(|policy| (policy.kind, policy.size.as_ref().map(ToString::to_string)))
        .collect::<Vec<_>>();
    assert_eq!(
        policies,
        [
            (OmpDistDataPolicyKind::Block, Some("n / 2".to_string())),
            (OmpDistDataPolicyKind::Cyclic, Some("3".to_string())),
            (OmpDistDataPolicyKind::Duplicate, None),
        ]
    );
    assert_eq!(
        locators[0].to_string(),
        "a[0:n][0:m][0:k] dist_data(block(n / 2), cyclic(3), duplicate)"
    );

    for source in [
        "#pragma omp target map(to: a dist_data())",
        "#pragma omp target map(to: a dist_data(block()))",
        "#pragma omp target map(to: a dist_data(cyclic(0)))",
        "#pragma omp target map(to: a dist_data(duplicate(2)))",
        "#pragma omp target map(to: a dist_data(Block))",
        "#pragma omp target map(to: a + b dist_data(block))",
        "#pragma omp target map(to: a dist_data(block) dist_data(block))",
    ] {
        assert!(c().parse(source).is_err(), "unexpectedly accepted {source}");
    }
}

#[test]
fn fortran_has_no_c_designators() {
    let parsed = fortran()
        .parse("!$omp parallel if(index(s, '[') > 0 .and. flag)")
        .expect("a bracket inside a Fortran character literal is data, not designator syntax");
    let OmpClausePayload::If { condition } = parsed.directive().clauses()[0].payload() else {
        panic!("expected a typed if clause");
    };
    assert!(matches!(
        condition.ast().kind,
        ExprKind::Binary {
            op: BinaryOp::LogicalAnd,
            ..
        }
    ));

    for source in [
        "!$omp target map(to: values[0])",
        "!$omp target map(to: *values)",
        "!$omp target map(to: &values)",
    ] {
        fortran()
            .parse(source)
            .expect_err("Fortran has no C designators");
    }
}

#[test]
fn exact_versions_are_ceilings() {
    let omp_three_one = c_exact(OpenMpVersion::V3_1);
    let error = omp_three_one
        .parse("#pragma omp target")
        .expect_err("OpenMP 3.1 has no target");
    assert_eq!(error.code(), DiagnosticCode::NotAvailableInVersion);

    let omp_four = c_exact(OpenMpVersion::V4_0);
    omp_four
        .parse("#pragma omp target")
        .expect("OpenMP 4.0 introduced target");
    let error = omp_four
        .parse("#pragma omp target defaultmap(tofrom: scalar)")
        .expect_err("OpenMP 4.0 has no defaultmap");
    assert_eq!(error.code(), DiagnosticCode::NotAvailableInVersion);
    let versioned = c()
        .parse("#pragma omp target defaultmap(tofrom: scalar)")
        .expect("the union policy accepts standardized OpenMP 4.5 syntax");
    assert!(
        !versioned
            .compatible_versions()
            .contains(OpenMpVersion::V4_0)
    );
    assert!(
        versioned
            .compatible_versions()
            .contains(OpenMpVersion::V4_5)
    );

    let omp_six = c_exact(OpenMpVersion::V6_0);
    omp_six
        .parse("#pragma omp master")
        .expect("a ceiling must not reject maintained historical syntax");

    let acc_two_five = acc_exact(OpenAccVersion::V2_5);
    let error = acc_two_five
        .parse("#pragma acc serial")
        .expect_err("OpenACC 2.5 has no serial");
    assert_eq!(error.code(), DiagnosticCode::NotAvailableInVersion);

    let acc_two_six = acc_exact(OpenAccVersion::V2_6);
    acc_two_six
        .parse("#pragma acc serial")
        .expect("OpenACC 2.6 introduced serial");
    let error = acc_two_five
        .parse("#pragma acc data no_create(a)")
        .expect_err("OpenACC 2.5 has no no_create");
    assert_eq!(error.code(), DiagnosticCode::NotAvailableInVersion);
    let versioned = acc()
        .parse("#pragma acc data no_create(a)")
        .expect("the union policy accepts standardized OpenACC 2.6 syntax");
    assert!(
        !versioned
            .compatible_versions()
            .contains(OpenAccVersion::V2_5)
    );
    assert!(
        versioned
            .compatible_versions()
            .contains(OpenAccVersion::V2_6)
    );
}

#[test]
fn array_shaping_locator_has_typed_dimensions_and_subscripts() {
    let parsed = c()
        .parse("#pragma omp target update from((([nx][ny+2])a)[0:nx][1])")
        .expect("array shaping is a locator");
    let OmpClausePayload::From { locators, .. } = parsed.directive().clauses()[0].payload() else {
        panic!("expected a typed from clause");
    };
    let [
        OmpLocator::ArrayShaping {
            dimensions,
            base,
            subscripts,
        },
    ] = locators.as_slice()
    else {
        panic!("expected one typed array-shaping locator");
    };
    assert_eq!(dimensions.len(), 2);
    assert_eq!(dimensions[0].to_string(), "nx");
    assert_eq!(dimensions[1].to_string(), "ny + 2");
    assert_eq!(base.to_string(), "a");
    assert!(matches!(
        subscripts.as_slice(),
        [
            OmpArrayShapingSubscript::Section {
                lower: Some(_),
                length: Some(_),
                stride: None,
            },
            OmpArrayShapingSubscript::Index(_),
        ]
    ));
}

#[test]
fn a_shape_binds_like_a_cast() {
    for source in [
        "#pragma omp target update from(([n])p)",
        "#pragma omp target update from(([n])p->q)",
        "#pragma omp target update from((([n])p->q))",
        "#pragma omp target update from(([n])*p, x)",
        "#pragma omp task depend(in: ([n][m])p)",
    ] {
        let parsed = c()
            .parse(source)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
        let (OmpClausePayload::From { locators, .. }
        | OmpClausePayload::Depend {
            dependence: OmpDependence::Locators { locators, .. },
            ..
        }) = parsed.directive().clauses()[0].payload()
        else {
            panic!("{source}: expected locators");
        };
        assert!(
            matches!(&locators[0], OmpLocator::ArrayShaping { subscripts, .. } if subscripts.is_empty()),
            "{source}"
        );
    }
    for source in [
        "#pragma omp target update from(([n])p + 1)",
        "#pragma omp target update from((([n])p + 1)[0])",
        "#pragma omp target update from(([])p)",
        "#pragma omp target update from(([n]))",
        "#pragma omp parallel private(([n])p)",
    ] {
        assert!(c().parse(source).is_err(), "unexpectedly accepted {source}");
    }
}

#[test]
fn fortran_locators_are_designators() {
    for source in [
        "!$omp target update from(a(1))",
        "!$omp target update from(a(1)%b)",
        "!$omp target update from(a%b(:, 2))",
        "!$omp target update from(pointer_to(x))",
    ] {
        fortran()
            .parse(source)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
    for source in [
        "!$omp target update from(a(1) + b)",
        "!$omp target update from(-a(1))",
        "!$omp target update from(a(1) .and. b)",
    ] {
        assert!(
            fortran().parse(source).is_err(),
            "unexpectedly accepted {source}"
        );
    }
}

#[test]
fn all_memory_belongs_to_output_dependences() {
    for source in [
        "#pragma omp task depend(out: omp_all_memory)",
        "#pragma omp task depend(inout: x, omp_all_memory)",
    ] {
        c().parse(source)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
    for source in [
        "#pragma omp task depend(in: omp_all_memory)",
        "#pragma omp task depend(depobj: omp_all_memory)",
        "#pragma omp task depend(out: omp_all_memory[0])",
        "#pragma omp task affinity(omp_all_memory)",
        "#pragma omp target update to(omp_all_memory)",
    ] {
        assert!(c().parse(source).is_err(), "unexpectedly accepted {source}");
    }
}

#[test]
fn dereferenced_depobj_is_a_checked_lvalue() {
    let parsed = c()
        .parse("#pragma omp task depend(depobj: *obj)")
        .expect("dereferenced depend object must parse");
    let OmpClausePayload::Depend { dependence, .. } = parsed.directive().clauses()[0].payload()
    else {
        panic!("expected a typed depend clause");
    };
    let OmpDependence::Depobjs { objects } = dependence else {
        panic!("expected typed depobj dependence");
    };
    assert!(matches!(
        objects.as_slice(),
        [object] if matches!(object.ast().kind,
            ExprKind::Unary { op: UnaryOp::Dereference, .. })
    ));
}

#[test]
fn original_reduction_modifier_has_typed_sharing() {
    let parsed = c()
        .parse("#pragma omp for reduction(original(private),+: sum_v)")
        .expect("the modifier has the argument as in OpenMP 6.0");
    let OmpClausePayload::Reduction { modifiers, .. } = parsed.directive().clauses()[0].payload()
    else {
        panic!("expected a typed reduction clause");
    };
    assert_eq!(
        modifiers.as_slice(),
        [ReductionModifier::Original(OriginalSharing::Private)]
    );
}

#[test]
fn cpp_this_is_a_locator() {
    let mapped = cpp()
        .parse("#pragma omp target map(this->values[0:count])")
        .expect("C++ this locator must parse");
    let OmpClausePayload::Map { locators, .. } = mapped.directive().clauses()[0].payload() else {
        panic!("expected a typed map clause");
    };
    assert!(matches!(locators.as_slice(), [OmpLocator::LValue(_)]));

    fortran()
        .parse("!$omp omp teams num_teams(4)")
        .expect_err("the sentinel has the word already");
}

#[test]
fn c_locators_are_lvalues() {
    for source in [
        "#pragma omp target map(to: obj.dist_data(x))",
        "#pragma omp target map(to: foo(a, dist_data(b)))",
        "#pragma omp target map(to: foo + dist_data(duplicate))",
        "#pragma omp target map(to: 1 + 2)",
    ] {
        c().parse(source)
            .expect_err("calls and sums aren't lvalues in C");
    }

    let source = "#pragma omp target map(to: first(a))";
    let parsed = cpp().parse(source).expect("a call can be an lvalue in C++");
    let OmpClausePayload::Map { locators, .. } = parsed.directive().clauses()[0].payload() else {
        panic!("expected a typed map clause");
    };
    assert!(matches!(
        locators.as_slice(),
        [OmpLocator::PotentialLValue(_)]
    ));
    assert_eq!(
        cpp()
            .parse_with_facts(source, &SemanticFacts::new())
            .unwrap_err()
            .code(),
        DiagnosticCode::MissingSemanticFact
    );
}

#[test]
fn compound_literals_are_lvalues_in_c() {
    for source in [
        "#pragma omp task depend(in: (int){1})",
        "#pragma omp task depend(in: ((struct s){.a = 1}))",
    ] {
        c().parse(source).expect("an object of its own");
        cpp().parse(source).expect_err("a temporary value");
    }
    c().parse("#pragma omp task depend(in: _Generic(x, int: a, default: 1))")
        .expect("the variable or a value");
    c().parse("#pragma omp task depend(in: _Generic(x, int: 1, default: 2))")
        .expect_err("a value in any case");
    cpp()
        .parse("#pragma omp task depend(in: (int[]){1, 2}[0])")
        .expect("an element is an lvalue");
}

#[test]
fn casts_to_references_are_lvalues() {
    fn locators(source: &str) -> Vec<OmpLocator> {
        let parsed = cpp()
            .parse(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        let OmpClausePayload::Depend {
            dependence: OmpDependence::Locators { locators, .. },
            ..
        } = parsed.directive().clauses()[0].payload()
        else {
            panic!("expected a typed depend clause");
        };
        locators.clone()
    }

    for cast in [
        "static_cast<int &>(a)",
        "(const T &)a",
        "(reinterpret_cast<int (&)[4]>(a))",
    ] {
        assert!(
            matches!(
                locators(&format!("#pragma omp task depend(in: {cast})")).as_slice(),
                [OmpLocator::LValue(_)]
            ),
            "{cast}"
        );
        for clause in [
            format!("#pragma omp task depend(depobj: {cast})"),
            format!("#pragma omp depobj({cast}) destroy"),
        ] {
            cpp()
                .parse(&clause)
                .unwrap_or_else(|error| panic!("{clause}: {error}"));
        }
    }
    // The type that the name means can be a reference.
    for cast in [
        "static_cast<T>(a)",
        "static_cast<typename T::type>(a)",
        "(decltype((a)))a",
    ] {
        assert!(
            matches!(
                locators(&format!("#pragma omp task depend(in: {cast})")).as_slice(),
                [OmpLocator::PotentialLValue(_)]
            ),
            "{cast}"
        );
    }
    for cast in ["(int)a", "static_cast<int &&>(a)", "(struct S)a"] {
        for clause in [
            format!("#pragma omp task depend(in: {cast})"),
            format!("#pragma omp task depend(depobj: {cast})"),
        ] {
            cpp().parse(&clause).expect_err(&clause);
        }
    }
    c().parse("#pragma omp task depend(in: (T)a)")
        .expect_err("casts aren't lvalues in C");
}

#[test]
fn a_star_means_all_devices() {
    for (source, expected) in [
        ("#pragma omp target device(*)", "target device(*)"),
        (
            "#pragma omp target device(target: *)",
            "target device(target: *)",
        ),
    ] {
        let parsed = c().parse(source).unwrap();
        assert_eq!(
            parsed.directive().clauses()[0].payload(),
            &OmpClausePayload::AllDevices
        );
        assert_eq!(parsed.directive().to_string(), expected);
    }
    let parsed = c().parse("#pragma omp target device(*p)").unwrap();
    assert!(matches!(
        parsed.directive().clauses()[0].payload(),
        OmpClausePayload::Device { .. }
    ));
    for source in [
        "#pragma omp target device(ancestor: *)",
        "#pragma omp target device(*, 1)",
        "#pragma omp target device()",
    ] {
        assert!(c().parse(source).is_err(), "{source}");
    }
}
