use super::*;
use crate::host::{
    AssignmentOp, BinaryOp, CTypeKind, CastStyle, ConstructorArguments, ExprKind, Literal,
    NameRoot, QualifiedName, Subscript, UnaryOp,
};
use crate::version::{CStandard, CppStandard};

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

/// Each expression is written in its canonical form, which has the same tree.
fn assert_expressions(language: HostLanguage, expressions: &[(&str, &str)]) {
    for (source, spelling) in expressions {
        let parsed = parse_expression(source, language)
            .unwrap_or_else(|error| panic!("rejected {source}: {error}"));
        assert_eq!(parsed.canonical(language).to_string(), *spelling);
        assert_eq!(parse_expression(spelling, language).as_ref(), Ok(&parsed));
    }
}

fn assert_rejected(language: HostLanguage, sources: &[&str]) {
    for source in sources {
        let parsed = parse_expression(source, language);
        assert!(parsed.is_err(), "accepted {source} as {parsed:?}");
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
fn three_way_comparison_binds_tighter_than_an_order() {
    for (source, operator) in [
        ("a <=> b < 0", BinaryOp::Less),
        ("a < b <=> c", BinaryOp::Less),
        ("a <=> b == c", BinaryOp::Equal),
        ("a << 1 <=> b + 1", BinaryOp::ThreeWay),
        ("a <=> b <=> c", BinaryOp::ThreeWay),
        ("f<a <=> b> <=> c", BinaryOp::ThreeWay),
    ] {
        let expression = cpp(source);
        assert_eq!(
            expression.canonical(HostLanguage::Cpp).to_string(),
            source,
            "in {source}"
        );
        assert!(
            matches!(expression.kind, ExprKind::Binary { op, .. } if op == operator),
            "in {source}"
        );
    }
    let is_accepted = |standard| {
        parse_expression_with_profile("a <=> b", HostLanguageProfile::Cpp(standard)).is_ok()
    };
    assert!(is_accepted(CppStandard::Cpp20));
    assert!(!is_accepted(CppStandard::Cpp17));
    assert_rejected(HostLanguage::C, &["a <=> b"]);
}

#[test]
fn rejects_unknown_syntax_instead_of_creating_opaque_node() {
    let error = parse_expression("a @ b", HostLanguage::Cpp).unwrap_err();
    assert!(matches!(error.kind, ParseErrorKind::Lexical(_)));
}

#[test]
fn types_decide_in_cpp_what_can_be_assigned_to() {
    let sources = [
        "(flag ? a : b) = c",
        "(a, b) = c",
        "(a = b) = c",
        "a + b = c",
        "-a = c",
        "++a = c",
        "++(flag ? a : b)",
        "(a + b)++",
    ];
    for source in sources {
        assert!(
            parse_expression(source, HostLanguage::Cpp).is_ok(),
            "{source}"
        );
        let Err(error) = parse_expression(source, HostLanguage::C) else {
            panic!("C accepts {source}");
        };
        assert!(
            matches!(
                error.kind,
                ParseErrorKind::InvalidAssignmentTarget | ParseErrorKind::InvalidIncrementTarget
            ),
            "{source}: {error}"
        );
    }
    for source in ["1 = c", "sizeof(a) = c", "(this) = c", "noexcept(a) = c"] {
        let error = parse_expression(source, HostLanguage::Cpp).unwrap_err();
        assert_eq!(error.kind, ParseErrorKind::InvalidAssignmentTarget);
    }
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

#[test]
fn casts_have_a_type_and_an_operand() {
    assert_expressions(
        HostLanguage::C,
        &[
            ("(int)x", "(int)x"),
            ("( unsigned  long )n * 2", "(unsigned long)n * 2"),
            ("(int)a + b", "(int)a + b"),
            ("(int)(a + b)", "(int)(a + b)"),
            ("(int)-1", "(int)-1"),
            ("-(int)x", "-(int)x"),
            ("(char)(int)x[2].y", "(char)(int)x[2].y"),
            ("((struct node *)p)->next", "((struct node *)p)->next"),
            ("*(const double *)p", "*(const double *)p"),
            ("(void (*)(int))f", "(void (*)(int))f"),
            ("(size_t)n", "(size_t)n"),
            ("(size_t)sizeof(int)", "(size_t)sizeof(int)"),
            ("(size_t)!x", "(size_t)!x"),
            ("sizeof(int)", "sizeof(int)"),
            ("sizeof (a)->b", "sizeof (a)->b"),
            ("a[(int)i]", "a[(int)i]"),
            ("(size_t)++n", "(size_t)++n"),
            ("(T)--(n)", "(T)--(n)"),
            ("(T)(int)x", "(T)(int)x"),
            ("(T)(U)(V *)x[1]", "(T)(U)(V *)x[1]"),
            ("(T)(U)(V)x", "(T)(U)(V)x"),
        ],
    );
    assert_expressions(
        HostLanguage::Cpp,
        &[
            ("(size_t)++n", "(size_t)++n"),
            ("(T)(int)x", "(T)(int)x"),
            ("(T)(U)(V)x", "(T)(U)(V)x"),
            ("static_cast<int>(x + 1)", "static_cast<int>(x + 1)"),
            ("const_cast<T *>(p)->f()", "const_cast<T *>(p)->f()"),
            (
                "reinterpret_cast<char (&)[4]>(x)[0]",
                "reinterpret_cast<char (&)[4]>(x)[0]",
            ),
            (
                "dynamic_cast<::ns::D &>(b).x",
                "dynamic_cast<::ns::D &>(b).x",
            ),
            (
                "static_cast<std::vector<std::vector<int>>>(x)",
                "static_cast<std::vector<std::vector<int>>>(x)",
            ),
            ("a<static_cast<int>(3)>::b", "a<static_cast<int>(3)>::b"),
            ("(T)::x", "(T)::x"),
            ("(std::vector<int> &)x", "(std::vector<int> &)x"),
            (
                "static_cast<int &>(x) = f(1)",
                "static_cast<int &>(x) = f(1)",
            ),
            ("v.at(0) += 2", "v.at(0) += 2"),
        ],
    );
    let ExprKind::Binary { left, .. } = cpp("(T *)p + 1").kind else {
        panic!("expected a sum")
    };
    let ExprKind::Cast {
        style: CastStyle::Parenthesized,
        type_name,
        operand,
    } = left.kind
    else {
        panic!("expected a cast on the left of the sum")
    };
    assert_eq!(type_name.to_string(), "T *");
    assert_eq!(operand.simple_identifier().unwrap().as_str(), "p");
}

/// Only the lookup of names could tell whether they are casts.
#[test]
fn operators_after_parenthesized_names_stay_operators() {
    for source in ["(a) - b", "(a) * b", "(a) & b", "(a) + b"] {
        assert!(matches!(cpp(source).kind, ExprKind::Binary { .. }));
    }
    assert!(matches!(cpp("(f)(x)").kind, ExprKind::Call { .. }));
    assert!(matches!(cpp("(a)[1]").kind, ExprKind::Subscript { .. }));
    assert!(matches!(cpp("(a)++").kind, ExprKind::Postfix { .. }));
    assert!(matches!(cpp("(a)++ * b").kind, ExprKind::Binary { .. }));
    assert!(matches!(cpp("(f)(x)++").kind, ExprKind::Postfix { .. }));
    assert!(matches!(cpp("(a)").kind, ExprKind::Parenthesized(_)));
}

#[test]
fn operators_that_cannot_follow_a_name_start_the_operand_of_a_cast() {
    let is_cast = |source, language| {
        let parsed = parse_expression(source, language)
            .unwrap_or_else(|error| panic!("rejected {source}: {error}"));
        matches!(parsed.kind, ExprKind::Cast { .. })
    };
    for language in [HostLanguage::C, HostLanguage::Cpp] {
        for source in ["(T)++n", "(T)(int)x", "(T)(U)(V)x", "(T)(x)++n"] {
            assert!(is_cast(source, language), "{source}");
        }
    }
    // C has no functions that these could call or change.
    assert!(is_cast("(T)--(*p)", HostLanguage::C));
    assert!(is_cast("(T)(x)++", HostLanguage::C));
    assert_rejected(
        HostLanguage::C,
        &["(a + b)++c", "(T)++3", "(f)(int)", "(T)(+)", "(3)(int)x"],
    );
}

#[test]
fn keywords_construct_values_in_cpp() {
    assert_expressions(
        HostLanguage::Cpp,
        &[
            ("int(x) + 1", "int(x) + 1"),
            ("unsigned()", "unsigned()"),
            ("signed(x)", "int(x)"),
            ("long(x)", "long(x)"),
            ("typename T::type(a, b).c", "typename T::type(a, b).c"),
            ("decltype(x)(y)", "decltype(x)(y)"),
            ("decltype(x)::value < 3", "decltype(x)::value < 3"),
            ("sizeof(int())", "sizeof(int ())"),
        ],
    );
    assert!(matches!(cpp("int(x)").kind, ExprKind::Construct { .. }));
    assert!(matches!(cpp("T(x)").kind, ExprKind::Call { .. }));
    let operand = |source| match cpp(source).kind {
        ExprKind::Sizeof(operand) => operand,
        other => panic!("expected sizeof, not {other:?}"),
    };
    assert!(matches!(
        operand("sizeof(int())"),
        TypeOrExpression::Type(_)
    ));
    assert!(matches!(
        operand("sizeof(int(int()))"),
        TypeOrExpression::Type(_)
    ));
    assert!(matches!(
        operand("sizeof(int(x))"),
        TypeOrExpression::Ambiguous { .. }
    ));
}

#[test]
fn malformed_casts_are_rejected() {
    assert_rejected(
        HostLanguage::C,
        &[
            "(int)",
            "(int[3])x",
            "(a[3])x",
            "(a(b))x",
            "(a + b)x",
            "(int +)x",
            "int(x)",
            "static_cast<int>(x)",
            "(T)::x",
            "(int)x = 3",
            "f(x) = 3",
        ],
    );
    assert_rejected(
        HostLanguage::Cpp,
        &[
            "static_cast<int>x",
            "static_cast<>(x)",
            "static_cast(x)",
            "static_cast<int, long>(x)",
            "static_cast<int>()",
            "unsigned int(x)",
            "int",
            "(int)",
            "3 = x",
        ],
    );
    assert_rejected(HostLanguage::Fortran, &["(a) b", "(real) b"]);
}

#[test]
fn both_readings_of_nested_parentheses_take_linear_time() {
    for (open, close) in [
        ("(a[", "]) x"),
        ("(a[", "])"),
        ("(a[", ""),
        ("(int)(", ")"),
        ("(T)(", ")"),
        ("(T)(", ")x"),
        ("(T)(a + ", ")"),
        ("(T)(a, (int)", ")x"),
        ("(T)++", ""),
        ("(T)(U)", "x"),
        ("(T){", "}"),
        ("sizeof (T){", "}"),
        ("sizeof (T[sizeof (T){", "}]){1}"),
        ("T<T{", "}>{1}"),
    ] {
        let depth = 20;
        let source = format!("{}1{}", open.repeat(depth), close.repeat(depth));
        // Whether it is accepted does not matter here.
        let _ = parse_expression(&source, HostLanguage::Cpp);
    }
}

#[test]
fn values_can_be_initialized_with_braces() {
    assert_expressions(
        HostLanguage::C,
        &[
            ("(struct p){1, 2}.x", "(struct p){1, 2}.x"),
            (
                "(T){ .a = 1, .b.c[2] = { 3 }, }",
                "(T){.a = 1, .b.c[2] = {3}}",
            ),
            ("(int[]){1, 2}[i]", "(int[]){1, 2}[i]"),
            ("(T[2]){[1] = x = 2}", "(T[2]){[1] = x = 2}"),
            ("&(T){}", "&(T){}"),
            ("sizeof (T){1}.a", "sizeof (T){1}.a"),
            ("(T){1} = b", "(T){1} = b"),
        ],
    );
    assert_expressions(
        HostLanguage::Cpp,
        &[
            ("T{1, 2}.x", "T{1, 2}.x"),
            (
                "std::array<int, 2>{{1, 2}}[0]",
                "std::array<int, 2>{{1, 2}}[0]",
            ),
            ("int{x} + unsigned{}", "int{x} + unsigned{}"),
            ("typename T::type{a}", "typename T::type{a}"),
            ("decltype(x)::type{a}", "decltype(x)::type{a}"),
            ("T{.a{1}, .b = 2}", "T{.a = {1}, .b = 2}"),
            ("(T){1}.x", "(T){1}.x"),
            ("sizeof(T{1})", "sizeof T{1}"),
            ("a < b{1} > 2", "a < b{1} > 2"),
        ],
    );
    assert!(matches!(
        cpp("T{1}").kind,
        ExprKind::Construct {
            arguments: ConstructorArguments::Braced(_),
            ..
        }
    ));
    assert_rejected(
        HostLanguage::C,
        &[
            "T{1}",
            "int{1}",
            "(T){1 2}",
            "(T){,}",
            "(T){.a 1}",
            "(T){.1 = 1}",
            "(T(int)){1}",
            "(T){1",
            "{1}",
        ],
    );
    assert_rejected(HostLanguage::Cpp, &["T{[0] = 1}", "T{1", "T{.a}", "{1}"]);
    assert_rejected(HostLanguage::Fortran, &["t{1}"]);
}

#[test]
fn braces_need_a_standard_that_has_them() {
    let is_accepted = |source, profile| parse_expression_with_profile(source, profile).is_ok();
    let c = |standard, source| is_accepted(source, HostLanguageProfile::C(standard));
    let cpp = |standard, source| is_accepted(source, HostLanguageProfile::Cpp(standard));
    assert!(!c(CStandard::C89, "(T){1}"));
    assert!(c(CStandard::C99, "(T){.a = 1}"));
    assert!(cpp(CppStandard::Cpp98, "(T){1}"));
    assert!(!cpp(CppStandard::Cpp98, "T{1}"));
    assert!(cpp(CppStandard::Cpp11, "T{1}"));
    assert!(!cpp(CppStandard::Cpp17, "T{.a = 1}"));
    assert!(cpp(CppStandard::Cpp20, "T{.a = 1}"));
}

#[test]
fn operators_on_types_are_expressions() {
    assert_expressions(
        HostLanguage::C,
        &[
            ("_Alignof(struct p *) + 1", "_Alignof(struct p *) + 1"),
            ("alignof(int[2])", "_Alignof(int[2])"),
            ("__alignof(T)", "__alignof__(T)"),
            ("__alignof__ x.a", "__alignof__ x.a"),
            (
                "_Generic(x, int: a, struct p *: b, default: c)[1]",
                "_Generic(x, int: a, struct p *: b, default: c)[1]",
            ),
            ("_Generic(x, int: a) = 1", "_Generic(x, int: a) = 1"),
        ],
    );
    assert_expressions(
        HostLanguage::Cpp,
        &[
            ("alignof(std::vector<int>)", "alignof(std::vector<int>)"),
            ("noexcept(f(x), g())", "noexcept(f(x) , g())"),
            ("sizeof...(Ts) * 2", "sizeof...(Ts) * 2"),
            ("sizeof ... ( Ts )", "sizeof...(Ts)"),
        ],
    );
    assert_rejected(
        HostLanguage::C,
        &[
            "sizeof...(Ts)",
            "_Generic(x)",
            "_Generic(x, int: 1, default: a + b) = 1",
            "_Generic(x, default: a, default: b)",
            "_Generic(x, a, b)",
            "_Alignof()",
            "noexcept(int)",
        ],
    );
    assert_rejected(
        HostLanguage::Cpp,
        &["noexcept x", "sizeof...(int)", "sizeof... Ts", "alignof"],
    );
}

#[test]
fn pointers_to_members_are_applied() {
    assert_expressions(
        HostLanguage::Cpp,
        &[
            ("a.*b", "a.*b"),
            ("(this->*f)(x)", "(this->*f)(x)"),
            ("*a.*b * 2", "*a.*b * 2"),
            ("a->*b = 1", "a->*b = 1"),
        ],
    );
    assert_rejected(HostLanguage::Cpp, &["a.*", ".*b"]);
    assert_rejected(HostLanguage::C, &["a.*b", "a->*b"]);
}

#[test]
fn integers_can_have_128_bits() {
    for language in [HostLanguage::C, HostLanguage::Cpp] {
        assert_expressions(
            language,
            &[
                ("(__int128)a", "(__int128)a"),
                ("(__int128 unsigned)a", "(unsigned __int128)a"),
                ("sizeof(signed __int128)", "sizeof(__int128)"),
            ],
        );
        assert_rejected(language, &["(long __int128)a", "__int128"]);
    }
}

#[test]
fn the_colons_of_a_section_can_touch() {
    for language in [HostLanguage::C, HostLanguage::Cpp] {
        assert_expressions(
            language,
            &[
                ("a[::2]", "a[::2]"),
                ("a[::]", "a[:]"),
                ("a[1::2]", "a[1::2]"),
                ("a[n::2]", "a[n::2]"),
                ("a[n::(s)]", "a[n::(s)]"),
                ("a[:n:2]", "a[:n:2]"),
            ],
        );
        assert_rejected(language, &["a[:::2]", "a[1::2:3]", "a[1::2::3]", "a::2"]);
    }
    assert_expressions(
        HostLanguage::C,
        &[("a[::n]", "a[::n]"), ("a[b::n]", "a[b::n]")],
    );
    assert!(matches!(
        cpp("a[b::n]").kind,
        ExprKind::Subscript {
            subscript: Subscript::Index(_),
            ..
        }
    ));
    assert_rejected(HostLanguage::C, &["b::n", "::n"]);
}
