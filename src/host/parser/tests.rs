use super::*;
use crate::host::{
    AssignmentOp, BinaryOp, CTypeKind, ExprKind, Literal, NameRoot, QualifiedName, Subscript,
    UnaryOp,
};
use crate::version::CStandard;

fn cpp(source: &str) -> Expr {
    parse_expression(source, HostLanguage::Cpp)
        .unwrap_or_else(|error| panic!("rejected {source}: {error}"))
}

fn name(expression: &Expr) -> &QualifiedName {
    match &expression.kind {
        ExprKind::Name(name) => name,
        other => panic!("expected a name, not {other:?}"),
    }
}

fn arguments(expression: &Expr) -> &[TypeOrExpression] {
    let segment = name(expression).segments.last().unwrap();
    segment.template_arguments.as_deref().unwrap()
}

fn assert_types(language: HostLanguage, types: &[(&str, &str)]) {
    for (source, spelling) in types {
        let parsed = TypeName::parse(source, language)
            .unwrap_or_else(|error| panic!("rejected {source}: {error}"));
        assert_eq!(parsed.to_string(), *spelling);
        assert_eq!(TypeName::parse(spelling, language).as_ref(), Ok(&parsed));
    }
}

#[test]
fn c_precedence_is_structural() {
    let expression = parse_expression("a + b * c", HostLanguage::C).unwrap();
    let ExprKind::Binary {
        op: BinaryOp::Add,
        right,
        ..
    } = expression.kind
    else {
        panic!("expected addition root")
    };
    assert!(matches!(
        right.kind,
        ExprKind::Binary {
            op: BinaryOp::Multiply,
            ..
        }
    ));
}

#[test]
fn parses_cpp_qualified_postfix_chain_and_section() {
    let expression =
        parse_expression("::ns::f(obj.member, ptr->field)[lo:len]", HostLanguage::Cpp).unwrap();
    assert!(matches!(
        expression.kind,
        ExprKind::Subscript {
            subscript: Subscript::Section(_),
            ..
        }
    ));
}

#[test]
fn parses_conditional_and_right_associative_assignment() {
    let expression = parse_expression("x = flag ? y : z = 2", HostLanguage::C).unwrap();
    assert!(matches!(
        expression.kind,
        ExprKind::Assignment {
            op: AssignmentOp::Assign,
            ..
        }
    ));
}

#[test]
fn fortran_power_binds_more_tightly_than_unary_minus() {
    let expression = parse_expression("-2**2", HostLanguage::Fortran).unwrap();
    let ExprKind::Unary {
        op: UnaryOp::Minus,
        operand,
    } = expression.kind
    else {
        panic!("expected unary minus")
    };
    assert!(matches!(
        operand.kind,
        ExprKind::Binary {
            op: BinaryOp::Power,
            ..
        }
    ));
}

#[test]
fn parses_fortran_component_and_section_triplet() {
    let expression =
        parse_expression("array(1:n:2, :)%field .ge. 0", HostLanguage::Fortran).unwrap();
    assert!(matches!(
        expression.kind,
        ExprKind::Binary {
            op: BinaryOp::GreaterEqual,
            ..
        }
    ));
}

#[test]
fn rejects_unknown_syntax_instead_of_creating_opaque_node() {
    let error = parse_expression("a @ b", HostLanguage::Cpp).unwrap_err();
    assert!(matches!(error.kind, ParseErrorKind::Lexical(_)));
}

#[test]
fn rejects_non_lvalue_assignment() {
    let error = parse_expression("(a + b) = c", HostLanguage::C).unwrap_err();
    assert_eq!(error.kind, ParseErrorKind::InvalidAssignmentTarget);
}

#[test]
fn malformed_inputs_return_errors_for_every_language() {
    let cases = [
        (HostLanguage::C, ""),
        (HostLanguage::C, "a +"),
        (HostLanguage::C, "f(, x)"),
        (HostLanguage::C, "a["),
        (HostLanguage::Cpp, "::"),
        (HostLanguage::Cpp, "object->"),
        (HostLanguage::Cpp, "f(x,)"),
        (HostLanguage::Cpp, "a @ b"),
        (HostLanguage::Fortran, "array("),
        (HostLanguage::Fortran, "array(1::2:3)"),
        (HostLanguage::Fortran, ".unknown."),
        (HostLanguage::Fortran, "value /= "),
    ];

    for (language, source) in cases {
        assert!(
            parse_expression(source, language).is_err(),
            "{language:?} parser unexpectedly accepted {source:?}"
        );
    }
}

#[test]
fn fortran_symbolic_not_equal_is_typed() {
    let expression = parse_expression("left /= right", HostLanguage::Fortran).unwrap();
    assert!(matches!(
        expression.kind,
        ExprKind::Binary {
            op: BinaryOp::NotEqual,
            ..
        }
    ));
}

#[test]
fn fortran_defined_operators_are_typed() {
    let unary = parse_expression(".normalize. value", HostLanguage::Fortran).unwrap();
    assert!(matches!(unary.kind, ExprKind::FortranDefinedUnary { .. }));

    let binary = parse_expression("left .combine. right", HostLanguage::Fortran).unwrap();
    assert!(matches!(binary.kind, ExprKind::FortranDefinedBinary { .. }));
}

#[test]
fn excessive_nesting_is_an_error_not_a_panic() {
    let source = format!("{}x{}", "(".repeat(300), ")".repeat(300));
    let error = parse_expression(&source, HostLanguage::C).unwrap_err();
    assert_eq!(error.kind, ParseErrorKind::NestingLimitExceeded);
}

#[test]
fn null_pointer_is_a_typed_literal() {
    for language in [HostLanguage::C, HostLanguage::Cpp] {
        let expression = parse_expression("nullptr", language).unwrap();
        assert!(matches!(
            expression.kind,
            ExprKind::Literal(Literal::NullPointer)
        ));
    }
}

#[test]
fn adjacent_stars_remain_two_c_operators() {
    let expression = parse_expression("left **right", HostLanguage::C).unwrap();
    let ExprKind::Binary {
        op: BinaryOp::Multiply,
        right,
        ..
    } = expression.kind
    else {
        panic!("expected multiplication")
    };
    assert!(matches!(
        right.kind,
        ExprKind::Unary {
            op: UnaryOp::Dereference,
            ..
        }
    ));
}

#[test]
fn compares_with_less_and_greater_unless_they_enclose_template_arguments() {
    for source in [
        "a < b > c",
        "a < b > -1",
        "a < b > +c",
        "a < b > !c",
        "a < b > ~c",
        "a < b > *c",
        "a < b > &c",
        "a < b > ++c",
        "a < b > --c",
        "a < b > (c)",
        "a<b> c",
        "a<b> 1",
    ] {
        let expression = cpp(source);
        let ExprKind::Binary {
            op: BinaryOp::Greater,
            left,
            ..
        } = expression.kind
        else {
            panic!("expected a comparison in {source}")
        };
        assert!(
            matches!(
                left.kind,
                ExprKind::Binary {
                    op: BinaryOp::Less,
                    ..
                }
            ),
            "expected another comparison in {source}"
        );
    }

    for (source, operator) in [
        ("value<T> + 1", BinaryOp::Add),
        ("value<T> - 1", BinaryOp::Subtract),
        ("value<T> * 2", BinaryOp::Multiply),
        ("value<T> & mask", BinaryOp::BitwiseAnd),
        ("value<T> == 1", BinaryOp::Equal),
        ("a < b > == c", BinaryOp::Equal),
    ] {
        let ExprKind::Binary { op, left, .. } = cpp(source).kind else {
            panic!("expected a binary operator in {source}")
        };
        assert_eq!(op, operator, "in {source}");
        assert_eq!(arguments(&left).len(), 1, "in {source}");
    }

    let comparison = cpp("a < b && c > d");
    assert!(matches!(
        comparison.kind,
        ExprKind::Binary {
            op: BinaryOp::LogicalAnd,
            ..
        }
    ));
}

#[test]
fn names_keep_their_template_arguments() {
    for source in [
        "factory<unsigned long>()",
        "factory<int>(value)",
        "factory<std::vector<int>>()",
    ] {
        let ExprKind::Call { callee, .. } = cpp(source).kind else {
            panic!("expected a call in {source}")
        };
        assert_eq!(arguments(&callee).len(), 1, "in {source}");
    }

    let expression = cpp("::ns::Trait<std::vector<int>>::enabled");
    let name = name(&expression);
    assert_eq!(name.root, NameRoot::Global);
    assert_eq!(name.segments.len(), 3);
    assert_eq!(name.segments[2].identifier.as_str(), "enabled");
    assert_eq!(name.simple_identifier(), None);
    let [TypeOrExpression::Name(element)] = name.segments[1].template_arguments.as_deref().unwrap()
    else {
        panic!("expected the name of a type")
    };
    assert_eq!(element.to_string(), "std::vector<int>");

    for source in [
        "object.template get<0>()",
        "pointer->template get<T>()",
        "T::template rebind<U>::other",
        "decltype(value)::size",
        "object.Base<int>::member",
        "a<>",
        "a<b<c<d>>>",
        "a<b<>>",
        "a<b<>, c<d<>>>",
        "a<b<c<>>>",
        "a<(b >> c)>",
    ] {
        assert_eq!(cpp(source).canonical(HostLanguage::Cpp).to_string(), source);
    }
}

#[test]
fn template_arguments_are_types_or_expressions() {
    let ExprKind::Call { callee, .. } = cpp("factory<int, 4, N, (N > 0), T(U), T[2], T *>()").kind
    else {
        panic!("expected a call")
    };
    assert!(matches!(
        arguments(&callee),
        [
            TypeOrExpression::Type(_),
            TypeOrExpression::Expression(_),
            TypeOrExpression::Name(_),
            TypeOrExpression::Expression(_),
            TypeOrExpression::Ambiguous { .. },
            TypeOrExpression::Ambiguous { .. },
            TypeOrExpression::Type(_),
        ]
    ));
    assert_eq!(
        callee.canonical(HostLanguage::Cpp).to_string(),
        "factory<int, 4, N, (N > 0), T(U), T[2], T *>"
    );
}

#[test]
fn spans_cover_what_was_parsed() {
    let source = " f< a<b> >( c [ 1 ] ) + d ";
    let expression = cpp(source);
    let ExprKind::Binary { left, right, .. } = &expression.kind else {
        panic!("expected an addition")
    };
    assert_eq!(left.span.slice(source), Ok("f< a<b> >( c [ 1 ] )"));
    assert_eq!(right.span.slice(source), Ok("d"));

    let source = "g<a<b>>()";
    let ExprKind::Call { callee, .. } = cpp(source).kind else {
        panic!("expected a call")
    };
    assert_eq!(callee.span.slice(source), Ok("g<a<b>>"));
}

#[test]
fn rejects_contradictory_or_incomplete_type_specifiers() {
    for source in [
        "int int",
        "int float",
        "const const int",
        "unsigned signed",
        "void int",
        "foo bar baz",
        "typename",
        "struct",
    ] {
        assert!(
            TypeName::parse(source, HostLanguage::Cpp).is_err(),
            "accepted malformed C++ type: {source}"
        );
    }
    for source in [
        "integer real",
        "integer integer",
        "foo bar",
        "type",
        "class",
    ] {
        assert!(
            TypeName::parse(source, HostLanguage::Fortran).is_err(),
            "accepted malformed Fortran type: {source}"
        );
    }
}

#[test]
fn retains_valid_structured_type_specifiers() {
    for source in [
        "unsigned long int",
        "const ns::T<U>*",
        "::std::size_t",
        "const ::ns::T*",
        "struct item",
        "decltype(value)",
    ] {
        TypeName::parse(source, HostLanguage::Cpp)
            .unwrap_or_else(|error| panic!("rejected valid C++ type {source}: {error}"));
    }
    for source in [
        "type(foo)",
        "class(*)",
        "integer(kind=8)",
        "double precision",
    ] {
        TypeName::parse(source, HostLanguage::Fortran)
            .unwrap_or_else(|error| panic!("rejected valid Fortran type {source}: {error}"));
    }
}

#[test]
fn c23_bit_precise_integer_specifiers_accept_only_one_sign_specifier() {
    let c23 = HostLanguageProfile::C(CStandard::C23);
    for source in [
        "_BitInt(32)",
        "signed _BitInt(64)",
        "unsigned _BitInt(16)",
        "const unsigned _BitInt(8) *",
        "_BitInt(32) unsigned",
        "_BitInt(16) const signed *",
    ] {
        TypeName::parse_with_profile(source, c23)
            .unwrap_or_else(|error| panic!("rejected valid C23 type {source}: {error}"));
    }

    for source in [
        "signed unsigned _BitInt(32)",
        "signed signed _BitInt(32)",
        "long _BitInt(32)",
        "int _BitInt(32)",
        "_BitInt(32) unsigned unsigned",
        "_BitInt(32) signed unsigned",
    ] {
        assert!(
            TypeName::parse_with_profile(source, c23).is_err(),
            "accepted invalid C23 type {source}"
        );
    }

    assert!(
        TypeName::parse_with_profile("signed _BitInt(32)", HostLanguageProfile::C(CStandard::C18),)
            .is_err(),
        "accepted a C23 type specifier under C18"
    );
    assert!(
        TypeName::parse("signed _BitInt(32)", HostLanguage::Cpp).is_err(),
        "accepted a C-only type specifier under C++"
    );
}

#[test]
fn malformed_type_syntax_is_a_hard_error() {
    for source in [
        "",
        "int)",
        "type(name",
        "int @",
        "vector<int",
        "int, long",
        "int +",
        "::",
        "::::ns::T",
        "::unsigned long",
        "::struct item",
    ] {
        assert!(
            TypeName::parse(source, HostLanguage::Cpp).is_err(),
            "`{source}` must fail"
        );
    }
}

#[test]
fn expression_token_bags_are_not_type_names() {
    for source in [
        "int + garbage",
        "foo = bar",
        "int ? x : y",
        "int && &&",
        "int (value = other)",
        "int [N +]",
    ] {
        assert!(
            TypeName::parse(source, HostLanguage::Cpp).is_err(),
            "expression-like token bag `{source}` must fail"
        );
    }
}

#[test]
fn c_and_cpp_abstract_declarators_remain_valid() {
    for source in [
        "int (*)(double, const char *)",
        "unsigned long (*)[N + 1]",
        "void (*)(int (*)(double))",
        "_Atomic(int) *",
        "typeof(value + 1) *",
    ] {
        assert!(
            TypeName::parse(source, HostLanguage::C).is_ok(),
            "valid C type `{source}` was rejected"
        );
    }

    for source in [
        "std::array<std::pair<int, long>, N + 1> const &",
        "void (*)(std::vector<int> const &, int (*)[4])",
        "int (Widget::*)(double) const",
        "decltype((value)) &&",
        "std::integral_constant<int, (N > 0 ? N : 1)>",
    ] {
        assert!(
            TypeName::parse(source, HostLanguage::Cpp).is_ok(),
            "valid C++ type `{source}` was rejected"
        );
    }
}

#[test]
fn malformed_cpp_template_arguments_are_hard_errors() {
    for source in [
        "f<int +>",
        "f<+>",
        "f<int && &&>",
        "outer<inner<int +>>",
        "outer<int, foo =>",
    ] {
        assert!(
            TypeName::parse(source, HostLanguage::Cpp).is_err(),
            "malformed template-id `{source}` must fail"
        );
    }
}

#[test]
fn fortran_type_forms_remain_structured() {
    for source in [
        "double precision",
        "type(my_type)",
        "class(*)",
        "character(len=*, kind=kind('a'))",
        "integer(kind=selected_int_kind(9))",
    ] {
        assert!(
            TypeName::parse(source, HostLanguage::Fortran).is_ok(),
            "valid Fortran type `{source}` was rejected"
        );
    }

    for source in ["integer + garbage", "type(foo) = bar", "real ? x : y"] {
        assert!(
            TypeName::parse(source, HostLanguage::Fortran).is_err(),
            "malformed Fortran type `{source}` must fail"
        );
    }
}

#[test]
fn types_of_c_are_trees() {
    assert_types(
        HostLanguage::C,
        &[
            ("const unsigned   long *", "const unsigned long *"),
            ("long unsigned const*", "const unsigned long *"),
            ("char const*const*", "const char *const *"),
            (
                "int(*)(double,const char*)",
                "int (*)(double, const char *)",
            ),
            ("void(void)", "void (void)"),
            ("int (*[4])[N+1]", "int (*[4])[N + 1]"),
            ("struct item *restrict", "struct item *__restrict"),
            ("enum color", "enum color"),
            ("_Atomic(int)*", "_Atomic int *"),
            ("unsigned _BitInt(8)", "unsigned _BitInt(8)"),
        ],
    );
    let parsed = TypeName::parse("int *[4]", HostLanguage::C).unwrap();
    let CTypeKind::Array { element, .. } = &parsed.c_type().unwrap().kind else {
        panic!("expected an array")
    };
    assert!(matches!(element.kind, CTypeKind::Pointer(_)));
}

#[test]
fn types_of_cpp_are_trees() {
    assert_types(
        HostLanguage::Cpp,
        &[
            (
                "std::vector<std::pair<int, 4>> const &",
                "const std::vector<std::pair<int, 4>> &",
            ),
            ("std :: vector < int >", "std::vector<int>"),
            ("std::set<int, std::less<> >", "std::set<int, std::less<>>"),
            ("Outer<Inner<Empty<>>>", "Outer<Inner<Empty<>>>"),
            ("typename T::value_type&&", "typename T::value_type &&"),
            (
                "int(Widget::*)(double)const",
                "int (Widget::*)(double) const",
            ),
            ("Number (::Widget::*)", "Number (::Widget::*)"),
            ("int ::Widget::* const *", "int (::Widget::*const *)"),
            ("decltype(a+b)", "decltype(a + b)"),
            ("void() noexcept", "void () noexcept"),
        ],
    );
}

#[test]
fn types_of_fortran_are_trees() {
    assert_types(
        HostLanguage::Fortran,
        &[
            ("integer(kind=8)", "integer(8)"),
            ("INTEGER ( 8 )", "integer(8)"),
            ("integer*4", "integer*4"),
            ("doubleprecision", "double precision"),
            ("character(len=*, kind=k)", "character(len=*, kind=k)"),
            ("character*(n)", "character*(n)"),
            ("type(matrix(8, n=*))", "type(matrix(8, n=*))"),
            ("class(*)", "class(*)"),
        ],
    );
}

#[test]
fn declarations_give_a_type_and_a_name() {
    for (language, source, type_name, variable) in [
        (HostLanguage::C, "struct vec v", "struct vec", "v"),
        (
            HostLanguage::C,
            "const int*const v",
            "const int *const",
            "v",
        ),
        (HostLanguage::Cpp, "ns::T<int> &v", "ns::T<int> &", "v"),
        (HostLanguage::Fortran, "type(vec) :: v", "type(vec)", "v"),
        (HostLanguage::Fortran, "vec_t::v", "vec_t", "v"),
    ] {
        let profile = HostLanguageProfile::latest(language);
        let (parsed, name) = parse_all(source, profile, |parser| parser.declaration()).unwrap();
        assert_eq!(parsed.to_string(), type_name);
        assert_eq!(name.as_str(), variable);
        let declaration = parsed.declaration(&name).to_string();
        let again = parse_all(&declaration, profile, |parser| parser.declaration());
        assert_eq!(again, Ok((parsed, name)));
    }
    for source in [
        "int",
        "int *",
        "int 1v",
        "v",
        "int v w",
        "int v, w",
        "int v[2]",
        "int (*v)()",
    ] {
        let profile = HostLanguageProfile::latest(HostLanguage::C);
        let parsed = parse_all(source, profile, |parser| parser.declaration());
        assert!(parsed.is_err(), "accepted {source}");
    }
}

#[test]
fn types_that_do_not_exist_are_errors() {
    for (source, error) in [
        ("int & *", TypeError::PointerToReference),
        ("int & &", TypeError::ReferenceToReference),
        ("void &", TypeError::ReferenceToVoid),
        ("int (&[2])", TypeError::ArrayOfReferences),
        ("void [2]", TypeError::ArrayOfVoid),
        ("int [2][]", TypeError::ArrayOfUnboundedArrays),
        ("int ()[2]", TypeError::FunctionReturnsArray),
        ("int ()()", TypeError::FunctionReturnsFunction),
        ("int (void, int)", TypeError::VoidParameter),
        ("const const int", TypeError::RepeatedQualifier),
        ("unsigned signed", TypeError::ConflictingSpecifiers),
        ("typename T", TypeError::UnqualifiedTypename),
    ] {
        let found = TypeName::parse(source, HostLanguage::Cpp).unwrap_err();
        assert_eq!(found.kind, ParseErrorKind::InvalidType(error), "{source}");
    }
}

#[test]
fn deep_nesting_is_an_error() {
    let deep = 300;
    let parentheses = format!("decltype({}x{})", "(".repeat(deep), ")".repeat(deep));
    let templates = format!("{}int{}", "a<".repeat(deep), ">".repeat(deep));
    let pointers = format!("int {}*{}", "(".repeat(deep), ")".repeat(deep));
    let ambiguous = format!("{}b{}", "a<c(".repeat(20), ")>".repeat(20));
    for source in [&parentheses, &templates, &pointers, &ambiguous] {
        let error = TypeName::parse(source, HostLanguage::Cpp).expect_err(source);
        assert_eq!(error.kind, ParseErrorKind::NestingLimitExceeded, "{source}");
    }
}
