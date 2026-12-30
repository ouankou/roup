//! Validated host-language identifiers and variable designators.
//!
//! A variable is represented by the same parsed expression tree used by every
//! other clause payload.  ROUP therefore has one authoritative representation
//! for names, member access, subscripts, and Fortran section triplets; it does
//! not copy those nodes into a second array-section model or retain a raw name.

use crate::c_layout::CLayout;
use std::fmt;

use crate::host::{BinaryOp, Expr, ExprKind, FortranArgument, HostLanguage, UnaryOp};

use super::{ClauseItem, Expression, ExpressionError};

pub use crate::host::{Identifier, IdentifierError};

/// A fully parsed expression whose root is a host-language variable
/// designator.
///
/// Construction is checked.  Literal, arithmetic, conditional, assignment,
/// and C/C++ call expressions cannot be smuggled into a locator list through
/// this type.  Fortran application syntax remains a designator because the
/// language deliberately leaves `a(i)` ambiguous between an array reference
/// and a function reference until name resolution.  The clauses of
/// `declare simd` can have `this` among the arguments of a function.
#[derive(CLayout, Clone, Debug, PartialEq)]
pub struct Variable {
    expression: Expression,
}

/// A fully parsed expression whose root is a host-language lvalue.
///
/// This is intentionally distinct from [`Variable`]. OpenMP locations such as
/// a C/C++ `depobj` argument also admit dereference expressions (`*pointer`),
/// while ordinary variable lists do not. Construction validates the typed host
/// tree and never retains an unchecked source string.
#[derive(CLayout, Clone, Debug, PartialEq)]
pub struct LValue {
    expression: Expression,
}

impl LValue {
    /// Parse and validate one lvalue expression.
    pub fn parse(source: impl AsRef<str>, language: HostLanguage) -> Result<Self, LValueError> {
        Self::from_expression(Expression::parse(source, language)?)
    }

    /// Validate an expression that has already been parsed.
    pub fn from_expression(expression: Expression) -> Result<Self, LValueError> {
        let valid = match expression.language() {
            language @ (HostLanguage::C | HostLanguage::Cpp) => {
                is_c_or_cpp_lvalue(expression.ast(), language)
            }
            HostLanguage::Fortran => is_designator(expression.ast()),
        };
        if valid {
            Ok(Self { expression })
        } else {
            Err(LValueError::NotLValue)
        }
    }

    /// The authoritative parsed expression.
    #[must_use]
    pub const fn expression(&self) -> &Expression {
        &self.expression
    }

    pub(crate) fn into_expression(self) -> Expression {
        self.expression
    }

    /// The authoritative host-language syntax tree.
    #[must_use]
    pub const fn ast(&self) -> &Expr {
        self.expression.ast()
    }

    /// Whether any subscript in this lvalue is an array section.
    #[must_use]
    pub fn has_array_section(&self) -> bool {
        designator_has_array_section(self.ast())
    }
}

impl fmt::Display for LValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.expression.fmt(formatter)
    }
}

/// Failure to construct a checked lvalue expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LValueError {
    Expression(ExpressionError),
    NotLValue,
}

impl fmt::Display for LValueError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Expression(error) => error.fmt(formatter),
            Self::NotLValue => formatter.write_str("expression is not an lvalue"),
        }
    }
}

impl std::error::Error for LValueError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Expression(error) => Some(error),
            Self::NotLValue => None,
        }
    }
}

impl From<ExpressionError> for LValueError {
    fn from(error: ExpressionError) -> Self {
        Self::Expression(error)
    }
}

/// Whether only the declarations of the program tell if the expression denotes
/// an object: functions can return references in C++, and in Fortran `a(1)` can
/// be an element or the call of a function with a pointer as result.
pub(super) fn can_be_lvalue(expression: &Expr, language: HostLanguage) -> bool {
    match language {
        HostLanguage::C => false,
        HostLanguage::Cpp => match &expression.kind {
            ExprKind::Parenthesized(inner) => can_be_lvalue(inner, language),
            ExprKind::Cast { type_name, .. } => type_name.can_name_reference(),
            ExprKind::Call { .. }
            | ExprKind::Conditional { .. }
            | ExprKind::Assignment { .. }
            | ExprKind::Binary {
                op: BinaryOp::Comma,
                ..
            } => true,
            _ => false,
        },
        HostLanguage::Fortran => is_designator(expression) && has_fortran_arguments(expression),
    }
}

fn has_fortran_arguments(designator: &Expr) -> bool {
    match &designator.kind {
        ExprKind::FortranApply { .. } => true,
        ExprKind::Parenthesized(inner) | ExprKind::Member { base: inner, .. } => {
            has_fortran_arguments(inner)
        }
        _ => false,
    }
}

fn is_c_or_cpp_lvalue(expression: &Expr, language: HostLanguage) -> bool {
    match &expression.kind {
        ExprKind::Name(_) | ExprKind::Member { .. } | ExprKind::Subscript { .. } => true,
        // It is what the chosen value is.
        ExprKind::GenericSelection { associations, .. } => associations
            .iter()
            .any(|association| is_c_or_cpp_lvalue(&association.value, language)),
        ExprKind::Parenthesized(inner) => is_c_or_cpp_lvalue(inner, language),
        ExprKind::Cast { type_name, .. } => type_name.is_lvalue_reference(),
        // It is an object of its own in C, but a temporary value in C++.
        ExprKind::CompoundLiteral { .. } => language == HostLanguage::C,
        ExprKind::Unary {
            op: UnaryOp::Dereference,
            ..
        }
        | ExprKind::Binary {
            op: BinaryOp::MemberPointerDot | BinaryOp::MemberPointerArrow,
            ..
        } => true,
        ExprKind::Literal(_)
        | ExprKind::This
        | ExprKind::Sizeof(_)
        | ExprKind::SizeofPack(_)
        | ExprKind::Alignof { .. }
        | ExprKind::Noexcept(_)
        | ExprKind::Construct { .. }
        | ExprKind::Unary { .. }
        | ExprKind::FortranDefinedUnary { .. }
        | ExprKind::Binary { .. }
        | ExprKind::FortranDefinedBinary { .. }
        | ExprKind::Conditional { .. }
        | ExprKind::Assignment { .. }
        | ExprKind::Call { .. }
        | ExprKind::Postfix { .. }
        | ExprKind::FortranApply { .. } => false,
    }
}

impl Variable {
    /// Parse and validate one variable designator.
    pub fn parse(source: impl AsRef<str>, language: HostLanguage) -> Result<Self, VariableError> {
        Self::from_expression(Expression::parse(source, language)?)
    }

    /// Validate an expression that has already been parsed.
    pub fn from_expression(expression: Expression) -> Result<Self, VariableError> {
        if is_designator(expression.ast()) {
            Ok(Self { expression })
        } else {
            Err(VariableError::NotDesignator)
        }
    }

    /// The authoritative parsed expression.
    #[must_use]
    pub const fn expression(&self) -> &Expression {
        &self.expression
    }

    /// The authoritative host-language syntax tree.
    #[must_use]
    pub const fn ast(&self) -> &Expr {
        self.expression.ast()
    }

    /// Whether this is a variable and no part of one
    #[must_use]
    pub const fn is_whole(&self) -> bool {
        matches!(self.ast().kind, ExprKind::Name(_))
    }

    /// Return the identifier for an unqualified, unsubscripted name.
    #[must_use]
    pub fn simple_identifier(&self) -> Option<&Identifier> {
        self.ast().simple_identifier()
    }

    /// The unqualified base identifier of this designator.
    ///
    /// For example, this returns `a` for `a.member[lower:length]`.  A
    /// qualified C++ name has no single local base identifier and returns
    /// `None`.
    #[must_use]
    pub fn root_identifier(&self) -> Option<&Identifier> {
        designator_root(self.ast())
    }

    /// Whether this designator has no subscript or Fortran argument list.
    #[must_use]
    pub fn is_scalar(&self) -> bool {
        designator_rank(self.ast()) == 0
    }

    /// Number of explicitly represented subscript dimensions.
    #[must_use]
    pub fn dimensions(&self) -> usize {
        designator_rank(self.ast())
    }

    /// Whether any dimension is represented by an array section rather than
    /// a single element subscript.
    #[must_use]
    pub fn has_array_section(&self) -> bool {
        designator_has_array_section(self.ast())
    }
}

impl ClauseItem {
    /// The variable that the expression is
    pub(crate) fn from_expression(expression: Expression) -> Option<Self> {
        is_designator(expression.ast()).then_some(Self::Variable(Variable { expression }))
    }

    /// The argument of a procedure that the expression is. The pointer `this`
    /// counts as one.
    pub(crate) fn from_argument(expression: Expression) -> Option<Self> {
        if matches!(expression.ast().kind, ExprKind::This) {
            Some(Self::Variable(Variable { expression }))
        } else {
            Self::from_expression(expression)
        }
    }
}

impl fmt::Display for Variable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.expression.fmt(formatter)
    }
}

/// Failure to construct a checked variable designator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariableError {
    Expression(ExpressionError),
    NotDesignator,
}

impl fmt::Display for VariableError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Expression(error) => error.fmt(formatter),
            Self::NotDesignator => formatter.write_str("expression is not a variable designator"),
        }
    }
}

impl std::error::Error for VariableError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Expression(error) => Some(error),
            Self::NotDesignator => None,
        }
    }
}

impl From<ExpressionError> for VariableError {
    fn from(error: ExpressionError) -> Self {
        Self::Expression(error)
    }
}

fn is_designator(expression: &Expr) -> bool {
    match &expression.kind {
        ExprKind::Name(_) => true,
        ExprKind::Parenthesized(inner) => is_designator(inner),
        ExprKind::Member { base, .. } | ExprKind::Subscript { base, .. } => is_designator(base),
        ExprKind::FortranApply {
            designator,
            arguments,
        } => {
            is_designator(designator)
                && arguments.iter().all(|argument| match argument {
                    FortranArgument::Positional(value) | FortranArgument::Keyword { value, .. } => {
                        !matches!(value.kind, ExprKind::Assignment { .. })
                    }
                    FortranArgument::Section(_) => true,
                })
        }
        ExprKind::Literal(_)
        | ExprKind::This
        | ExprKind::Sizeof(_)
        | ExprKind::SizeofPack(_)
        | ExprKind::Alignof { .. }
        | ExprKind::Noexcept(_)
        | ExprKind::GenericSelection { .. }
        | ExprKind::Cast { .. }
        | ExprKind::Construct { .. }
        | ExprKind::CompoundLiteral { .. }
        | ExprKind::Unary { .. }
        | ExprKind::FortranDefinedUnary { .. }
        | ExprKind::Binary { .. }
        | ExprKind::FortranDefinedBinary { .. }
        | ExprKind::Conditional { .. }
        | ExprKind::Assignment { .. }
        | ExprKind::Call { .. }
        | ExprKind::Postfix { .. } => false,
    }
}

fn designator_rank(expression: &Expr) -> usize {
    match &expression.kind {
        ExprKind::Parenthesized(inner) | ExprKind::Member { base: inner, .. } => {
            designator_rank(inner)
        }
        ExprKind::Subscript { base, .. } => designator_rank(base) + 1,
        ExprKind::FortranApply {
            designator,
            arguments,
        } => designator_rank(designator) + arguments.len(),
        _ => 0,
    }
}

fn designator_has_array_section(expression: &Expr) -> bool {
    match &expression.kind {
        ExprKind::Parenthesized(inner) | ExprKind::Member { base: inner, .. } => {
            designator_has_array_section(inner)
        }
        ExprKind::Subscript { base, subscript } => {
            matches!(subscript, crate::host::Subscript::Section(_))
                || designator_has_array_section(base)
        }
        ExprKind::FortranApply {
            designator,
            arguments,
        } => {
            designator_has_array_section(designator)
                || arguments
                    .iter()
                    .any(|argument| matches!(argument, FortranArgument::Section(_)))
        }
        ExprKind::Name(_) | ExprKind::This => false,
        ExprKind::Literal(_)
        | ExprKind::Sizeof(_)
        | ExprKind::SizeofPack(_)
        | ExprKind::Alignof { .. }
        | ExprKind::Noexcept(_)
        | ExprKind::GenericSelection { .. }
        | ExprKind::Cast { .. }
        | ExprKind::Construct { .. }
        | ExprKind::CompoundLiteral { .. }
        | ExprKind::Unary { .. }
        | ExprKind::FortranDefinedUnary { .. }
        | ExprKind::Binary { .. }
        | ExprKind::FortranDefinedBinary { .. }
        | ExprKind::Conditional { .. }
        | ExprKind::Assignment { .. }
        | ExprKind::Call { .. }
        | ExprKind::Postfix { .. } => false,
    }
}

fn designator_root(expression: &Expr) -> Option<&Identifier> {
    match &expression.kind {
        ExprKind::Name(name) => name.simple_identifier(),
        ExprKind::Parenthesized(inner)
        | ExprKind::Member { base: inner, .. }
        | ExprKind::Subscript { base: inner, .. }
        | ExprKind::FortranApply {
            designator: inner, ..
        } => designator_root(inner),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::host::{ExprKind, FortranArgument, SectionSemantics, Subscript};

    use super::*;

    #[test]
    fn identifier_construction_is_strict() {
        assert_eq!(Identifier::new("value").unwrap().as_str(), "value");
        assert_eq!(Identifier::new(""), Err(IdentifierError::Empty));
        assert!(Identifier::new(" two").is_err());
        assert!(Identifier::new("a-b").is_err());
    }

    #[test]
    fn c_designator_reuses_host_subscript_tree() {
        let variable = Variable::parse("object.values[lower:length]", HostLanguage::C).unwrap();
        assert_eq!(
            variable.root_identifier().map(Identifier::as_str),
            Some("object")
        );
        assert_eq!(variable.dimensions(), 1);
        assert!(!variable.is_scalar());
        let ExprKind::Subscript { subscript, .. } = &variable.ast().kind else {
            panic!("expected subscript designator")
        };
        let Subscript::Section(section) = subscript else {
            panic!("expected array section")
        };
        assert_eq!(section.semantics, SectionSemantics::CLength);
        assert_eq!(variable.to_string(), "object.values[lower:length]");
    }

    #[test]
    fn fortran_designator_preserves_upper_bound_semantics() {
        let variable = Variable::parse("array(1:upper:2, :)%field", HostLanguage::Fortran).unwrap();
        assert_eq!(variable.dimensions(), 2);
        let ExprKind::Member { base, .. } = &variable.ast().kind else {
            panic!("expected component designator")
        };
        let ExprKind::FortranApply { arguments, .. } = &base.kind else {
            panic!("expected Fortran application")
        };
        let FortranArgument::Section(section) = &arguments[0] else {
            panic!("expected section triplet")
        };
        assert_eq!(section.semantics, SectionSemantics::FortranUpperBound);
        assert_eq!(variable.to_string(), "array(1:upper:2, :)%field");
    }

    #[test]
    fn non_designators_are_hard_errors() {
        for source in ["1", "a + b", "flag ? a : b", "call(a)"] {
            assert!(
                Variable::parse(source, HostLanguage::C).is_err(),
                "`{source}` must not become a variable"
            );
        }
    }
}
