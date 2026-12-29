//! The spelling of names and types.

use super::ast::{
    Expr, HostLanguage, Identifier, NameRoot, NameSegment, QualifiedName, TypeOrExpression,
};
use super::render::Renderer;
use super::types::{
    CArrayBound, CExceptionSpecification, CFunctionType, CParameters, CQualifiers,
    CReferenceQualifier, CType, CTypeKeyword, CTypeKind, FortranCharacterLength,
    FortranKindSelector, FortranNumericType, FortranType, FortranTypeParameterValue,
    FortranTypeSpecifier, FundamentalType, TypeName, TypeNameKind, TypeofOperator,
};
use std::fmt::{self, Formatter};

impl fmt::Display for TypeName {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Renderer::new(self.language()).type_name(f, self)
    }
}

/// The declaration of one variable
struct Declaration<'a> {
    type_name: &'a TypeName,
    variable: &'a Identifier,
}

impl TypeName {
    /// How a variable of the type is declared.
    #[must_use]
    pub fn declaration<'a>(&'a self, variable: &'a Identifier) -> impl fmt::Display + 'a {
        Declaration {
            type_name: self,
            variable,
        }
    }
}

impl fmt::Display for Declaration<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let renderer = Renderer::new(self.type_name.language());
        match self.type_name.kind() {
            TypeNameKind::C(c_type) => renderer.c_type(f, c_type, Some(self.variable)),
            TypeNameKind::Fortran(fortran_type) => {
                renderer.fortran_type(f, fortran_type)?;
                write!(f, " :: {}", self.variable)
            }
        }
    }
}

// Only C++ has names with more than an identifier.

impl fmt::Display for QualifiedName {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Renderer::new(HostLanguage::Cpp).qualified_name(f, self)
    }
}

/// Includes the `::` behind it.
impl fmt::Display for NameRoot {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Renderer::new(HostLanguage::Cpp).name_root(f, self)
    }
}

impl fmt::Display for NameSegment {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        Renderer::new(HostLanguage::Cpp).name_segment(f, self)
    }
}

/// What the text before the next part of a declarator ends with
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ending {
    Word,
    Operator,
}

impl Renderer {
    pub(super) fn qualified_name(
        &self,
        f: &mut Formatter<'_>,
        name: &QualifiedName,
    ) -> fmt::Result {
        self.name_root(f, &name.root)?;
        for (index, segment) in name.segments.iter().enumerate() {
            if index > 0 {
                f.write_str("::")?;
            }
            self.name_segment(f, segment)?;
        }
        Ok(())
    }

    fn name_root(&self, f: &mut Formatter<'_>, root: &NameRoot) -> fmt::Result {
        match root {
            NameRoot::Local => Ok(()),
            NameRoot::Global => f.write_str("::"),
            NameRoot::Decltype(operand) => {
                self.operator_with_operand(f, "decltype", operand)?;
                f.write_str("::")
            }
        }
    }

    fn name_segment(&self, f: &mut Formatter<'_>, segment: &NameSegment) -> fmt::Result {
        if segment.has_template_keyword {
            f.write_str("template ")?;
        }
        write!(f, "{}", segment.identifier)?;
        let Some(arguments) = &segment.template_arguments else {
            return Ok(());
        };
        f.write_str("<")?;
        self.list(f, arguments, |f, argument| {
            self.type_or_expression(f, argument)
        })?;
        f.write_str(">")
    }

    pub(super) fn type_or_expression(
        &self,
        f: &mut Formatter<'_>,
        operand: &TypeOrExpression,
    ) -> fmt::Result {
        match operand {
            TypeOrExpression::Type(type_name) => self.type_name(f, type_name),
            TypeOrExpression::Name(name) => self.qualified_name(f, name),
            TypeOrExpression::Expression(expression)
            | TypeOrExpression::Ambiguous { expression, .. } => self.expression(f, expression, 0),
        }
    }

    pub(super) fn list<T>(
        &self,
        f: &mut Formatter<'_>,
        items: &[T],
        write: impl Fn(&mut Formatter<'_>, &T) -> fmt::Result,
    ) -> fmt::Result {
        for (index, item) in items.iter().enumerate() {
            if index > 0 {
                f.write_str(", ")?;
            }
            write(f, item)?;
        }
        Ok(())
    }

    fn operator_with_operand(
        &self,
        f: &mut Formatter<'_>,
        operator: &str,
        operand: &Expr,
    ) -> fmt::Result {
        write!(f, "{operator}(")?;
        self.expression(f, operand, 0)?;
        f.write_str(")")
    }

    /// The type in front of `(value)`, which only a single word can name
    pub(super) fn constructed_type(
        &self,
        f: &mut Formatter<'_>,
        type_name: &TypeName,
    ) -> fmt::Result {
        match type_name.c_type().map(|c_type| &c_type.kind) {
            Some(CTypeKind::Fundamental(FundamentalType::UnsignedInt)) => f.write_str("unsigned"),
            _ => self.type_name(f, type_name),
        }
    }

    fn type_name(&self, f: &mut Formatter<'_>, type_name: &TypeName) -> fmt::Result {
        match type_name.kind() {
            TypeNameKind::C(c_type) => self.c_type(f, c_type, None),
            TypeNameKind::Fortran(fortran_type) => self.fortran_type(f, fortran_type),
        }
    }

    fn c_type(
        &self,
        f: &mut Formatter<'_>,
        c_type: &CType,
        name: Option<&Identifier>,
    ) -> fmt::Result {
        let ending = self.before_name(f, c_type)?;
        if let Some(name) = name {
            separate(f, ending)?;
            write!(f, "{name}")?;
        } else if matches!(c_type.kind, CTypeKind::Function(_)) {
            separate(f, ending)?;
        }
        self.after_name(f, c_type)
    }

    /// The specifiers and the operators in front of the declared name
    fn before_name(&self, f: &mut Formatter<'_>, c_type: &CType) -> Result<Ending, fmt::Error> {
        let qualifiers = c_type.qualifiers;
        let (derived_from, member_of, operator) = match &c_type.kind {
            CTypeKind::Array { element, .. } => return self.before_name(f, element),
            CTypeKind::Function(function) => return self.before_name(f, &function.result),
            CTypeKind::Pointer(pointee) => (pointee, None, "*"),
            CTypeKind::MemberPointer { class, pointee } => (pointee, Some(class), "::*"),
            CTypeKind::Reference {
                is_rvalue,
                referent,
            } => (referent, None, if *is_rvalue { "&&" } else { "&" }),
            specified => {
                if !qualifiers.is_empty() {
                    write_qualifiers(f, qualifiers)?;
                    f.write_str(" ")?;
                }
                self.specified_type(f, specified)?;
                return Ok(Ending::Word);
            }
        };
        let ending = self.before_name(f, derived_from)?;
        separate(f, ending)?;
        if needs_parentheses(c_type, derived_from) {
            f.write_str("(")?;
        }
        if let Some(class) = member_of {
            self.qualified_name(f, class)?;
        }
        f.write_str(operator)?;
        if qualifiers.is_empty() {
            return Ok(Ending::Operator);
        }
        write_qualifiers(f, qualifiers)?;
        Ok(Ending::Word)
    }

    /// The bounds and parameters behind the declared name
    fn after_name(&self, f: &mut Formatter<'_>, c_type: &CType) -> fmt::Result {
        match &c_type.kind {
            CTypeKind::Array { element, bound } => {
                f.write_str("[")?;
                match bound {
                    CArrayBound::Unspecified => {}
                    CArrayBound::Star => f.write_str("*")?,
                    CArrayBound::Expression(bound) => self.expression(f, bound, 0)?,
                }
                f.write_str("]")?;
                self.after_name(f, element)
            }
            CTypeKind::Function(function) => {
                self.parameters(f, function)?;
                self.after_name(f, &function.result)
            }
            CTypeKind::Pointer(derived_from)
            | CTypeKind::MemberPointer {
                pointee: derived_from,
                ..
            }
            | CTypeKind::Reference {
                referent: derived_from,
                ..
            } => {
                if needs_parentheses(c_type, derived_from) {
                    f.write_str(")")?;
                }
                self.after_name(f, derived_from)
            }
            _ => Ok(()),
        }
    }

    fn parameters(&self, f: &mut Formatter<'_>, function: &CFunctionType) -> fmt::Result {
        f.write_str("(")?;
        if let CParameters::List {
            parameters,
            is_variadic,
        } = &function.parameters
        {
            self.list(f, parameters, |f, parameter| {
                self.c_type(f, &parameter.parameter_type, parameter.name.as_ref())
            })?;
            match (parameters.is_empty(), is_variadic) {
                (true, false) if self.language == HostLanguage::C => f.write_str("void")?,
                (true, true) => f.write_str("...")?,
                (false, true) => f.write_str(", ...")?,
                (_, false) => {}
            }
        }
        f.write_str(")")?;
        if !function.qualifiers.is_empty() {
            f.write_str(" ")?;
            write_qualifiers(f, function.qualifiers)?;
        }
        f.write_str(match function.reference {
            None => "",
            Some(CReferenceQualifier::Lvalue) => " &",
            Some(CReferenceQualifier::Rvalue) => " &&",
        })?;
        match &function.exceptions {
            CExceptionSpecification::Unspecified => Ok(()),
            CExceptionSpecification::Noexcept => f.write_str(" noexcept"),
            CExceptionSpecification::NoexceptIf(condition) => {
                self.operator_with_operand(f, " noexcept", condition)
            }
        }
    }

    fn specified_type(&self, f: &mut Formatter<'_>, kind: &CTypeKind) -> fmt::Result {
        match kind {
            CTypeKind::Fundamental(fundamental) => f.write_str(self.fundamental(*fundamental)),
            CTypeKind::ComplexNumber(base) => write!(f, "{} _Complex", self.fundamental(*base)),
            CTypeKind::ImaginaryNumber(base) => write!(f, "{} _Imaginary", self.fundamental(*base)),
            CTypeKind::BitInt { is_unsigned, width } => self.operator_with_operand(
                f,
                if *is_unsigned {
                    "unsigned _BitInt"
                } else {
                    "_BitInt"
                },
                width,
            ),
            CTypeKind::Named { keyword, name } => {
                f.write_str(match keyword {
                    None => "",
                    Some(CTypeKeyword::Struct) => "struct ",
                    Some(CTypeKeyword::Union) => "union ",
                    Some(CTypeKeyword::Enum) => "enum ",
                    Some(CTypeKeyword::Class) => "class ",
                    Some(CTypeKeyword::Typename) => "typename ",
                })?;
                self.qualified_name(f, name)
            }
            CTypeKind::Typeof { operator, operand } => {
                f.write_str(match operator {
                    TypeofOperator::Typeof => "typeof(",
                    TypeofOperator::TypeofUnqual => "typeof_unqual(",
                    TypeofOperator::GnuTypeof => "__typeof__(",
                })?;
                self.type_or_expression(f, operand)?;
                f.write_str(")")
            }
            CTypeKind::Decltype(operand) => self.operator_with_operand(f, "decltype", operand),
            CTypeKind::Pointer(_)
            | CTypeKind::MemberPointer { .. }
            | CTypeKind::Reference { .. }
            | CTypeKind::Array { .. }
            | CTypeKind::Function(_) => {
                unreachable!("a derived type is written around the declared name")
            }
        }
    }

    fn fundamental(&self, fundamental: FundamentalType) -> &'static str {
        match fundamental {
            FundamentalType::Void => "void",
            // C has `bool` only since C23, but `_Bool` in all standards.
            FundamentalType::Bool if self.language == HostLanguage::C => "_Bool",
            FundamentalType::Bool => "bool",
            FundamentalType::Char => "char",
            FundamentalType::SignedChar => "signed char",
            FundamentalType::UnsignedChar => "unsigned char",
            FundamentalType::WcharT => "wchar_t",
            FundamentalType::Char8 => "char8_t",
            FundamentalType::Char16 => "char16_t",
            FundamentalType::Char32 => "char32_t",
            FundamentalType::Short => "short",
            FundamentalType::UnsignedShort => "unsigned short",
            FundamentalType::Int => "int",
            FundamentalType::UnsignedInt => "unsigned int",
            FundamentalType::Long => "long",
            FundamentalType::UnsignedLong => "unsigned long",
            FundamentalType::LongLong => "long long",
            FundamentalType::UnsignedLongLong => "unsigned long long",
            FundamentalType::Int128 => "__int128",
            FundamentalType::UnsignedInt128 => "unsigned __int128",
            FundamentalType::Float => "float",
            FundamentalType::Double => "double",
            FundamentalType::LongDouble => "long double",
            FundamentalType::Decimal32 => "_Decimal32",
            FundamentalType::Decimal64 => "_Decimal64",
            FundamentalType::Decimal128 => "_Decimal128",
        }
    }

    fn fortran_type(&self, f: &mut Formatter<'_>, fortran_type: &FortranType) -> fmt::Result {
        match fortran_type {
            FortranType::Numeric { base, kind } => {
                f.write_str(match base {
                    FortranNumericType::Integer => "integer",
                    FortranNumericType::Real => "real",
                    FortranNumericType::Complex => "complex",
                    FortranNumericType::Logical => "logical",
                })?;
                match kind {
                    FortranKindSelector::Default => Ok(()),
                    FortranKindSelector::Kind(kind) => self.operator_with_operand(f, "", kind),
                    FortranKindSelector::Bytes(bytes) => write!(f, "*{bytes}"),
                }
            }
            FortranType::DoublePrecision => f.write_str("double precision"),
            FortranType::DoubleComplex => f.write_str("double complex"),
            FortranType::Character { length, kind } => {
                f.write_str("character")?;
                if let FortranCharacterLength::Star(length) = length {
                    f.write_str("*(")?;
                    self.type_parameter_value(f, length)?;
                    return f.write_str(")");
                }
                let length = match length {
                    FortranCharacterLength::Selector(length) => Some(length),
                    _ => None,
                };
                if length.is_none() && kind.is_none() {
                    return Ok(());
                }
                f.write_str("(")?;
                if let Some(length) = length {
                    f.write_str("len=")?;
                    self.type_parameter_value(f, length)?;
                }
                if let Some(kind) = kind {
                    f.write_str(if length.is_some() { ", kind=" } else { "kind=" })?;
                    self.expression(f, kind, 0)?;
                }
                f.write_str(")")
            }
            FortranType::Derived {
                specifier,
                name,
                parameters,
            } => {
                f.write_str(match specifier {
                    FortranTypeSpecifier::Bare => "",
                    FortranTypeSpecifier::Type => "type(",
                    FortranTypeSpecifier::Class => "class(",
                })?;
                write!(f, "{name}")?;
                if !parameters.is_empty() {
                    f.write_str("(")?;
                    self.list(f, parameters, |f, parameter| {
                        if let Some(name) = &parameter.name {
                            write!(f, "{name}=")?;
                        }
                        self.type_parameter_value(f, &parameter.value)
                    })?;
                    f.write_str(")")?;
                }
                match specifier {
                    FortranTypeSpecifier::Bare => Ok(()),
                    FortranTypeSpecifier::Type | FortranTypeSpecifier::Class => f.write_str(")"),
                }
            }
            FortranType::Assumed => f.write_str("type(*)"),
            FortranType::UnlimitedPolymorphic => f.write_str("class(*)"),
        }
    }

    fn type_parameter_value(
        &self,
        f: &mut Formatter<'_>,
        value: &FortranTypeParameterValue,
    ) -> fmt::Result {
        match value {
            FortranTypeParameterValue::Expression(value) => self.expression(f, value, 0),
            FortranTypeParameterValue::Assumed => f.write_str("*"),
            FortranTypeParameterValue::Deferred => f.write_str(":"),
        }
    }
}

fn separate(f: &mut Formatter<'_>, ending: Ending) -> fmt::Result {
    f.write_str(match ending {
        Ending::Word => " ",
        Ending::Operator => "",
    })
}

/// Whether the operator of a derived type needs parentheses around it and the
/// declared name
fn needs_parentheses(c_type: &CType, derived_from: &CType) -> bool {
    // A bound or parameters behind the name would belong to the operator.
    let has_suffix = matches!(
        derived_from.kind,
        CTypeKind::Array { .. } | CTypeKind::Function(_)
    );
    // `T ::C::*` would name `T::C`.
    let has_global_class = matches!(
        &c_type.kind,
        CTypeKind::MemberPointer { class, .. } if class.root == NameRoot::Global
    );
    has_suffix || has_global_class
}

fn write_qualifiers(f: &mut Formatter<'_>, qualifiers: CQualifiers) -> fmt::Result {
    let words = [
        (qualifiers.is_const, "const"),
        (qualifiers.is_volatile, "volatile"),
        (qualifiers.is_restrict, "__restrict"),
        (qualifiers.is_atomic, "_Atomic"),
    ];
    let mut separator = "";
    for (_, word) in words.into_iter().filter(|(is_set, _)| *is_set) {
        write!(f, "{separator}{word}")?;
        separator = " ";
    }
    Ok(())
}
