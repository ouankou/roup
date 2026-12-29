//! Nodes for the names and types of the host language.

use super::{ClauseField, NodeRecord, host_expr_node, host_node, profile_fields, semantic_node};
use roup::host::{
    CArrayBound, CExceptionSpecification, CFunctionType, CParameter, CParameters, CQualifiers,
    CReferenceQualifier, CType, CTypeKeyword, CTypeKind, FortranCharacterLength,
    FortranKindSelector, FortranNumericType, FortranType, FortranTypeParameterValue,
    FortranTypeSpecifier, FundamentalType, Identifier, NameRoot, NameSegment, QualifiedName,
    TypeName, TypeNameKind, TypeOrExpression, TypeofOperator,
};

pub(super) fn host_name_node(name: &QualifiedName) -> NodeRecord {
    let mut node = host_scope_node(&name.root, &name.segments);
    node.fields.push(ClauseField::string(
        crate::ROUP_FIELD_CANONICAL_SPELLING,
        "canonical_spelling",
        name.to_string().as_str(),
    ));
    node
}

/// Where the lookup of a name starts and the parts that `::` separates
pub(super) fn host_scope_node(root: &NameRoot, segments: &[NameSegment]) -> NodeRecord {
    let mut fields = vec![ClauseField::nodes(
        crate::ROUP_FIELD_SEGMENTS,
        "segments",
        segments.iter().map(name_segment_node).collect(),
    )];
    let variant = match root {
        NameRoot::Local => crate::ROUP_HOST_NAME_LOCAL,
        NameRoot::Global => crate::ROUP_HOST_NAME_GLOBAL,
        NameRoot::Decltype(operand) => {
            fields.push(ClauseField::node(
                crate::ROUP_FIELD_OPERAND,
                "operand",
                host_expr_node(operand),
            ));
            crate::ROUP_HOST_NAME_DECLTYPE
        }
    };
    semantic_node(crate::ROUP_NODE_FAMILY_HOST_NAME, variant, fields)
}

fn name_segment_node(segment: &NameSegment) -> NodeRecord {
    let mut fields = vec![
        ClauseField::string(crate::ROUP_FIELD_NAME, "name", &segment.identifier),
        ClauseField::boolean(
            crate::ROUP_FIELD_TEMPLATE_KEYWORD,
            "template_keyword",
            segment.has_template_keyword,
        ),
    ];
    let variant = match &segment.template_arguments {
        None => crate::ROUP_HOST_NAME_SEGMENT_IDENTIFIER,
        Some(arguments) => {
            fields.push(ClauseField::nodes(
                crate::ROUP_FIELD_ARGUMENTS,
                "arguments",
                arguments.iter().map(type_or_expression_node).collect(),
            ));
            crate::ROUP_HOST_NAME_SEGMENT_TEMPLATE_ID
        }
    };
    semantic_node(crate::ROUP_NODE_FAMILY_HOST_NAME_SEGMENT, variant, fields)
}

pub(super) fn type_or_expression_node(operand: &TypeOrExpression) -> NodeRecord {
    let type_field = |type_name: &TypeName| {
        ClauseField::type_name(crate::ROUP_FIELD_TYPE_NAME, "type_name", type_name)
    };
    let expression_field = |expression| {
        ClauseField::node(
            crate::ROUP_FIELD_VALUE,
            "expression",
            host_expr_node(expression),
        )
    };
    let (variant, fields) = match operand {
        TypeOrExpression::Type(type_name) => (
            crate::ROUP_HOST_TYPE_OR_EXPRESSION_TYPE,
            vec![type_field(type_name)],
        ),
        TypeOrExpression::Expression(expression) => (
            crate::ROUP_HOST_TYPE_OR_EXPRESSION_EXPRESSION,
            vec![expression_field(expression)],
        ),
        TypeOrExpression::Name(name) => (
            crate::ROUP_HOST_TYPE_OR_EXPRESSION_NAME,
            vec![ClauseField::string(crate::ROUP_FIELD_NAME, "name", name)],
        ),
        TypeOrExpression::Ambiguous {
            type_name,
            expression,
        } => (
            crate::ROUP_HOST_TYPE_OR_EXPRESSION_AMBIGUOUS,
            vec![type_field(type_name), expression_field(expression)],
        ),
    };
    semantic_node(
        crate::ROUP_NODE_FAMILY_HOST_TYPE_OR_EXPRESSION,
        variant,
        fields,
    )
}

pub(super) fn host_type_name_node(type_name: &TypeName) -> NodeRecord {
    let (variant, node) = match type_name.kind() {
        TypeNameKind::C(c_type) => (crate::ROUP_HOST_TYPE_NAME_C, c_type_node(c_type)),
        TypeNameKind::Fortran(fortran_type) => (
            crate::ROUP_HOST_TYPE_NAME_FORTRAN,
            fortran_type_node(fortran_type),
        ),
    };
    let mut fields = vec![
        ClauseField::node(crate::ROUP_FIELD_TYPE, "type", node),
        ClauseField::string(
            crate::ROUP_FIELD_CANONICAL_SPELLING,
            "canonical_spelling",
            type_name.to_string().as_str(),
        ),
    ];
    fields.extend(profile_fields(type_name.profile()));
    host_node(
        crate::ROUP_NODE_FAMILY_HOST_TYPE_NAME,
        variant,
        type_name.span(),
        fields,
    )
}

fn type_field(c_type: &CType) -> ClauseField {
    ClauseField::node(crate::ROUP_FIELD_TYPE, "type", c_type_node(c_type))
}

fn fundamental_field(fundamental: FundamentalType) -> ClauseField {
    ClauseField::u32(
        crate::ROUP_FIELD_KIND,
        "kind",
        fundamental_type(fundamental),
    )
}

fn qualifiers_field(qualifiers: CQualifiers) -> ClauseField {
    let qualifiers = [
        (qualifiers.is_const, crate::ROUP_HOST_C_QUALIFIER_CONST),
        (
            qualifiers.is_volatile,
            crate::ROUP_HOST_C_QUALIFIER_VOLATILE,
        ),
        (
            qualifiers.is_restrict,
            crate::ROUP_HOST_C_QUALIFIER_RESTRICT,
        ),
        (qualifiers.is_atomic, crate::ROUP_HOST_C_QUALIFIER_ATOMIC),
    ];
    ClauseField::u32s(
        crate::ROUP_FIELD_QUALIFIERS,
        "qualifiers",
        qualifiers
            .into_iter()
            .filter_map(|(is_present, qualifier)| is_present.then_some(qualifier))
            .collect(),
    )
}

/// A derived type has the type that it is derived from as its `type`.
fn c_type_node(c_type: &CType) -> NodeRecord {
    let mut fields = vec![qualifiers_field(c_type.qualifiers)];
    let variant = match &c_type.kind {
        CTypeKind::Fundamental(fundamental) => {
            fields.push(fundamental_field(*fundamental));
            crate::ROUP_HOST_C_TYPE_FUNDAMENTAL
        }
        CTypeKind::ComplexNumber(fundamental) => {
            fields.push(fundamental_field(*fundamental));
            crate::ROUP_HOST_C_TYPE_COMPLEX
        }
        CTypeKind::ImaginaryNumber(fundamental) => {
            fields.push(fundamental_field(*fundamental));
            crate::ROUP_HOST_C_TYPE_IMAGINARY
        }
        CTypeKind::BitInt { is_unsigned, width } => {
            fields.push(ClauseField::boolean(
                crate::ROUP_FIELD_UNSIGNED,
                "unsigned",
                *is_unsigned,
            ));
            fields.push(ClauseField::node(
                crate::ROUP_FIELD_WIDTH,
                "width",
                host_expr_node(width),
            ));
            crate::ROUP_HOST_C_TYPE_BIT_INT
        }
        CTypeKind::Named { keyword, name } => {
            if let Some(keyword) = keyword {
                fields.push(ClauseField::u32(
                    crate::ROUP_FIELD_KEYWORD,
                    "keyword",
                    c_type_keyword(*keyword),
                ));
            }
            fields.push(ClauseField::string(crate::ROUP_FIELD_NAME, "name", name));
            crate::ROUP_HOST_C_TYPE_NAMED
        }
        CTypeKind::Typeof { operator, operand } => {
            fields.push(ClauseField::u32(
                crate::ROUP_FIELD_OPERATOR,
                "operator",
                match operator {
                    TypeofOperator::Typeof => crate::ROUP_HOST_TYPEOF_STANDARD,
                    TypeofOperator::TypeofUnqual => crate::ROUP_HOST_TYPEOF_UNQUAL,
                    TypeofOperator::GnuTypeof => crate::ROUP_HOST_TYPEOF_GNU,
                },
            ));
            fields.push(ClauseField::node(
                crate::ROUP_FIELD_OPERAND,
                "operand",
                type_or_expression_node(operand),
            ));
            crate::ROUP_HOST_C_TYPE_TYPEOF
        }
        CTypeKind::Decltype(operand) => {
            fields.push(ClauseField::node(
                crate::ROUP_FIELD_OPERAND,
                "operand",
                host_expr_node(operand),
            ));
            crate::ROUP_HOST_C_TYPE_DECLTYPE
        }
        CTypeKind::Pointer(pointee) => {
            fields.push(type_field(pointee));
            crate::ROUP_HOST_C_TYPE_POINTER
        }
        CTypeKind::MemberPointer { class, pointee } => {
            fields.push(type_field(pointee));
            fields.push(ClauseField::string(crate::ROUP_FIELD_CLASS, "class", class));
            crate::ROUP_HOST_C_TYPE_MEMBER_POINTER
        }
        CTypeKind::Reference {
            is_rvalue,
            referent,
        } => {
            fields.push(type_field(referent));
            fields.push(ClauseField::u32(
                crate::ROUP_FIELD_REFERENCE,
                "reference",
                if *is_rvalue {
                    crate::ROUP_HOST_C_REFERENCE_RVALUE
                } else {
                    crate::ROUP_HOST_C_REFERENCE_LVALUE
                },
            ));
            crate::ROUP_HOST_C_TYPE_REFERENCE
        }
        CTypeKind::Array { element, bound } => {
            fields.push(type_field(element));
            fields.push(ClauseField::u32(
                crate::ROUP_FIELD_BOUND,
                "bound",
                match bound {
                    CArrayBound::Unspecified => crate::ROUP_HOST_C_BOUND_UNSPECIFIED,
                    CArrayBound::Star => crate::ROUP_HOST_C_BOUND_STAR,
                    CArrayBound::Expression(_) => crate::ROUP_HOST_C_BOUND_EXPRESSION,
                },
            ));
            if let CArrayBound::Expression(size) = bound {
                fields.push(ClauseField::node(
                    crate::ROUP_FIELD_VALUE,
                    "size",
                    host_expr_node(size),
                ));
            }
            crate::ROUP_HOST_C_TYPE_ARRAY
        }
        CTypeKind::Function(function) => {
            push_function_fields(&mut fields, function);
            crate::ROUP_HOST_C_TYPE_FUNCTION
        }
    };
    semantic_node(crate::ROUP_NODE_FAMILY_HOST_C_TYPE, variant, fields)
}

/// The type of a function without a prototype has no `parameters`.
fn push_function_fields(fields: &mut Vec<ClauseField>, function: &CFunctionType) {
    fields.push(type_field(&function.result));
    if let CParameters::List {
        parameters,
        is_variadic,
    } = &function.parameters
    {
        fields.push(ClauseField::nodes(
            crate::ROUP_FIELD_PARAMETERS,
            "parameters",
            parameters.iter().map(c_parameter_node).collect(),
        ));
        fields.push(ClauseField::boolean(
            crate::ROUP_FIELD_VARIADIC,
            "variadic",
            *is_variadic,
        ));
    }
    let mut member = qualifiers_field(function.qualifiers);
    member.id = crate::ROUP_FIELD_MEMBER_QUALIFIERS;
    member.name = "member_qualifiers";
    fields.push(member);
    if let Some(reference) = function.reference {
        fields.push(ClauseField::u32(
            crate::ROUP_FIELD_REFERENCE,
            "reference",
            match reference {
                CReferenceQualifier::Lvalue => crate::ROUP_HOST_C_REFERENCE_LVALUE,
                CReferenceQualifier::Rvalue => crate::ROUP_HOST_C_REFERENCE_RVALUE,
            },
        ));
    }
    fields.push(ClauseField::u32(
        crate::ROUP_FIELD_EXCEPTIONS,
        "exceptions",
        match &function.exceptions {
            CExceptionSpecification::Unspecified => crate::ROUP_HOST_C_EXCEPTIONS_UNSPECIFIED,
            CExceptionSpecification::Noexcept => crate::ROUP_HOST_C_EXCEPTIONS_NOEXCEPT,
            CExceptionSpecification::NoexceptIf(_) => crate::ROUP_HOST_C_EXCEPTIONS_NOEXCEPT_IF,
        },
    ));
    if let CExceptionSpecification::NoexceptIf(condition) = &function.exceptions {
        fields.push(ClauseField::node(
            crate::ROUP_FIELD_CONDITION,
            "condition",
            host_expr_node(condition),
        ));
    }
}

fn c_parameter_node(parameter: &CParameter) -> NodeRecord {
    let mut fields = vec![type_field(&parameter.parameter_type)];
    push_name(&mut fields, parameter.name.as_ref());
    semantic_node(crate::ROUP_NODE_FAMILY_HOST_C_PARAMETER, 1, fields)
}

fn push_name(fields: &mut Vec<ClauseField>, name: Option<&Identifier>) {
    if let Some(name) = name {
        fields.push(ClauseField::string(crate::ROUP_FIELD_NAME, "name", name));
    }
}

fn fundamental_type(fundamental: FundamentalType) -> u32 {
    use FundamentalType as F;
    match fundamental {
        F::Void => crate::ROUP_HOST_C_VOID,
        F::Bool => crate::ROUP_HOST_C_BOOL,
        F::Char => crate::ROUP_HOST_C_CHAR,
        F::SignedChar => crate::ROUP_HOST_C_SIGNED_CHAR,
        F::UnsignedChar => crate::ROUP_HOST_C_UNSIGNED_CHAR,
        F::WcharT => crate::ROUP_HOST_C_WCHAR_T,
        F::Char8 => crate::ROUP_HOST_C_CHAR8,
        F::Char16 => crate::ROUP_HOST_C_CHAR16,
        F::Char32 => crate::ROUP_HOST_C_CHAR32,
        F::Short => crate::ROUP_HOST_C_SHORT,
        F::UnsignedShort => crate::ROUP_HOST_C_UNSIGNED_SHORT,
        F::Int => crate::ROUP_HOST_C_INT,
        F::UnsignedInt => crate::ROUP_HOST_C_UNSIGNED_INT,
        F::Long => crate::ROUP_HOST_C_LONG,
        F::UnsignedLong => crate::ROUP_HOST_C_UNSIGNED_LONG,
        F::LongLong => crate::ROUP_HOST_C_LONG_LONG,
        F::UnsignedLongLong => crate::ROUP_HOST_C_UNSIGNED_LONG_LONG,
        F::Int128 => crate::ROUP_HOST_C_INT128,
        F::UnsignedInt128 => crate::ROUP_HOST_C_UNSIGNED_INT128,
        F::Float => crate::ROUP_HOST_C_FLOAT,
        F::Double => crate::ROUP_HOST_C_DOUBLE,
        F::LongDouble => crate::ROUP_HOST_C_LONG_DOUBLE,
        F::Decimal32 => crate::ROUP_HOST_C_DECIMAL32,
        F::Decimal64 => crate::ROUP_HOST_C_DECIMAL64,
        F::Decimal128 => crate::ROUP_HOST_C_DECIMAL128,
    }
}

fn c_type_keyword(keyword: CTypeKeyword) -> u32 {
    match keyword {
        CTypeKeyword::Struct => crate::ROUP_HOST_C_KEYWORD_STRUCT,
        CTypeKeyword::Union => crate::ROUP_HOST_C_KEYWORD_UNION,
        CTypeKeyword::Enum => crate::ROUP_HOST_C_KEYWORD_ENUM,
        CTypeKeyword::Class => crate::ROUP_HOST_C_KEYWORD_CLASS,
        CTypeKeyword::Typename => crate::ROUP_HOST_C_KEYWORD_TYPENAME,
    }
}

fn fortran_type_node(fortran_type: &FortranType) -> NodeRecord {
    let mut fields = Vec::new();
    let variant = match fortran_type {
        FortranType::Numeric { base, kind } => {
            match kind {
                FortranKindSelector::Default => {}
                FortranKindSelector::Kind(kind) => fields.push(ClauseField::node(
                    crate::ROUP_FIELD_KIND,
                    "kind",
                    host_expr_node(kind),
                )),
                FortranKindSelector::Bytes(bytes) => {
                    fields.push(ClauseField::u32(crate::ROUP_FIELD_WIDTH, "bytes", *bytes))
                }
            }
            match base {
                FortranNumericType::Integer => crate::ROUP_HOST_FORTRAN_TYPE_INTEGER,
                FortranNumericType::Real => crate::ROUP_HOST_FORTRAN_TYPE_REAL,
                FortranNumericType::Complex => crate::ROUP_HOST_FORTRAN_TYPE_COMPLEX,
                FortranNumericType::Logical => crate::ROUP_HOST_FORTRAN_TYPE_LOGICAL,
            }
        }
        FortranType::DoublePrecision => crate::ROUP_HOST_FORTRAN_TYPE_DOUBLE_PRECISION,
        FortranType::DoubleComplex => crate::ROUP_HOST_FORTRAN_TYPE_DOUBLE_COMPLEX,
        FortranType::Character { length, kind } => {
            match length {
                FortranCharacterLength::Default => {}
                // `character*4` and `character(4)` are the same type.
                FortranCharacterLength::Selector(length) | FortranCharacterLength::Star(length) => {
                    fields.push(ClauseField::node(
                        crate::ROUP_FIELD_LENGTH,
                        "length",
                        fortran_type_parameter_node(None, length),
                    ));
                }
            }
            if let Some(kind) = kind {
                fields.push(ClauseField::node(
                    crate::ROUP_FIELD_KIND,
                    "kind",
                    host_expr_node(kind),
                ));
            }
            crate::ROUP_HOST_FORTRAN_TYPE_CHARACTER
        }
        FortranType::Derived {
            specifier,
            name,
            parameters,
        } => {
            fields.push(ClauseField::u32(
                crate::ROUP_FIELD_KEYWORD,
                "keyword",
                match specifier {
                    FortranTypeSpecifier::Bare => crate::ROUP_HOST_FORTRAN_KEYWORD_NONE,
                    FortranTypeSpecifier::Type => crate::ROUP_HOST_FORTRAN_KEYWORD_TYPE,
                    FortranTypeSpecifier::Class => crate::ROUP_HOST_FORTRAN_KEYWORD_CLASS,
                },
            ));
            fields.push(ClauseField::string(crate::ROUP_FIELD_NAME, "name", name));
            fields.push(ClauseField::nodes(
                crate::ROUP_FIELD_PARAMETERS,
                "parameters",
                parameters
                    .iter()
                    .map(|parameter| {
                        fortran_type_parameter_node(parameter.name.as_ref(), &parameter.value)
                    })
                    .collect(),
            ));
            crate::ROUP_HOST_FORTRAN_TYPE_DERIVED
        }
        FortranType::Assumed => crate::ROUP_HOST_FORTRAN_TYPE_ASSUMED,
        FortranType::UnlimitedPolymorphic => crate::ROUP_HOST_FORTRAN_TYPE_UNLIMITED_POLYMORPHIC,
    };
    semantic_node(crate::ROUP_NODE_FAMILY_HOST_FORTRAN_TYPE, variant, fields)
}

fn fortran_type_parameter_node(
    name: Option<&Identifier>,
    value: &FortranTypeParameterValue,
) -> NodeRecord {
    let mut fields = Vec::new();
    push_name(&mut fields, name);
    let variant = match value {
        FortranTypeParameterValue::Expression(value) => {
            fields.push(ClauseField::node(
                crate::ROUP_FIELD_VALUE,
                "value",
                host_expr_node(value),
            ));
            crate::ROUP_HOST_FORTRAN_TYPE_PARAMETER_EXPRESSION
        }
        FortranTypeParameterValue::Assumed => crate::ROUP_HOST_FORTRAN_TYPE_PARAMETER_ASSUMED,
        FortranTypeParameterValue::Deferred => crate::ROUP_HOST_FORTRAN_TYPE_PARAMETER_DEFERRED,
    };
    semantic_node(
        crate::ROUP_NODE_FAMILY_HOST_FORTRAN_TYPE_PARAMETER,
        variant,
        fields,
    )
}
