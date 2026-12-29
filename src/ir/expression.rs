//! Strict host-language expressions used by the semantic IR.
//!
//! Every `Expression` owns a fully classified [`crate::host`] syntax tree.
//! Unsupported or malformed input is an error: there is no string-only mode,
//! opaque node, or best-effort fallback.  The tree carries spans of the source
//! that it was read from, and no text of it.

use crate::c_layout::CLayout;
use std::fmt;

use crate::host::{self, HostLanguage};
use crate::version::HostLanguageProfile;

pub use crate::host::{
    BinaryOp as BinaryOperator, Expr as ExpressionAst, ExprKind as ExpressionKind,
    UnaryOp as UnaryOperator,
};

/// Maximum recursion depth for recursively nested typed directive structures.
///
/// This bounds nested metadirective variants, nested applied directives, and
/// recursive braced initializers. Inputs that would exceed the limit are hard
/// errors; the parser never relies on a process stack overflow as validation.
pub const MAX_STRUCTURAL_NESTING_DEPTH: u16 = 32;

/// A fully parsed host-language expression.
#[derive(CLayout, Clone, Debug)]
pub struct Expression {
    #[c_layout(skip)]
    profile: HostLanguageProfile,
    ast: host::Expr,
}

impl Expression {
    /// Parse an expression for a concrete C, C++, or Fortran host language.
    pub fn parse(source: impl AsRef<str>, language: HostLanguage) -> Result<Self, ExpressionError> {
        Self::parse_with_profile(source, HostLanguageProfile::latest(language))
    }

    /// Parse using an exact host-language standard profile.
    pub fn parse_with_profile(
        source: impl AsRef<str>,
        profile: HostLanguageProfile,
    ) -> Result<Self, ExpressionError> {
        let ast = host::parse_expression_with_profile(source.as_ref(), profile)?;
        Ok(Self { profile, ast })
    }

    pub(crate) const fn from_ast(ast: host::Expr, profile: HostLanguageProfile) -> Self {
        Self { profile, ast }
    }

    /// The authoritative typed syntax tree.
    #[must_use]
    pub const fn ast(&self) -> &host::Expr {
        &self.ast
    }

    /// The concrete language used to parse and render this expression.
    #[must_use]
    pub const fn language(&self) -> HostLanguage {
        self.profile.language()
    }

    /// Exact host standard used to classify the expression.
    #[must_use]
    pub const fn profile(&self) -> HostLanguageProfile {
        self.profile
    }
}

impl PartialEq for Expression {
    fn eq(&self, other: &Self) -> bool {
        self.profile == other.profile && self.ast == other.ast
    }
}

impl fmt::Display for Expression {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.ast.canonical(self.language()).fmt(formatter)
    }
}

/// Failure to select or parse an expression language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpressionError {
    Parse(host::ParseError),
}

impl fmt::Display for ExpressionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(error) => {
                write!(formatter, "invalid expression at {}: {error}", error.span)
            }
        }
    }
}

impl std::error::Error for ExpressionError {}

impl From<host::ParseError> for ExpressionError {
    fn from(error: host::ParseError) -> Self {
        Self::Parse(error)
    }
}

#[cfg(test)]
mod tests {
    use crate::host::{BinaryOp, ExprKind, MemberAccess, Subscript, TypeOrExpression};

    use super::*;

    #[test]
    fn valid_nested_c_expression_is_fully_typed() {
        let expression =
            Expression::parse("flag ? data[index + 1] : call(-x, y)", HostLanguage::C).unwrap();
        assert!(matches!(
            expression.ast().kind,
            ExprKind::Conditional { .. }
        ));
        assert!(!format!("{expression}").is_empty());
    }

    #[test]
    fn valid_nested_cpp_expression_is_fully_typed() {
        let expression = Expression::parse(
            "::ns::factory(obj.member)->values[lower:length]",
            HostLanguage::Cpp,
        )
        .unwrap();
        let ExprKind::Subscript { base, subscript } = &expression.ast().kind else {
            panic!("expected subscript root")
        };
        assert!(matches!(subscript, Subscript::Section(_)));
        assert!(matches!(
            base.kind,
            ExprKind::Member {
                access: MemberAccess::Arrow,
                ..
            }
        ));
    }

    #[test]
    fn cpp_keywords_are_expressions() {
        let source = "this->ready";
        let expression = Expression::parse(source, HostLanguage::Cpp)
            .expect("standard C++ this expressions must parse strictly");
        let ExprKind::Member {
            base,
            access: MemberAccess::Arrow,
            member,
        } = &expression.ast().kind
        else {
            panic!("expected a typed C++ member expression");
        };
        assert_eq!(member.to_string(), "ready");
        assert!(matches!(&base.kind, ExprKind::This));

        let sizeof = Expression::parse("sizeof(int)", HostLanguage::Cpp).unwrap();
        assert!(matches!(
            sizeof.ast().kind,
            ExprKind::Sizeof(TypeOrExpression::Type(_))
        ));

        let name = Expression::parse("sizeof(n)", HostLanguage::Cpp).unwrap();
        assert!(matches!(
            name.ast().kind,
            ExprKind::Sizeof(TypeOrExpression::Name(_))
        ));

        let expression = Expression::parse("sizeof(n + 1)", HostLanguage::Cpp).unwrap();
        assert!(matches!(
            expression.ast().kind,
            ExprKind::Sizeof(TypeOrExpression::Expression(_))
        ));

        let global = Expression::parse("sizeof(::std::size_t)", HostLanguage::Cpp).unwrap();
        assert!(matches!(
            global.ast().kind,
            ExprKind::Sizeof(TypeOrExpression::Name(_))
        ));
        assert_eq!(global.to_string(), "sizeof(::std::size_t)");
    }

    #[test]
    fn cpp_template_arguments_keep_required_token_separators() {
        let expression = Expression::parse("factory<unsigned long>()", HostLanguage::Cpp).unwrap();
        assert_eq!(expression.to_string(), "factory<unsigned long>()");
    }

    #[test]
    fn sizeof_preserves_required_type_token_separators() {
        for (source, expected) in [
            ("sizeof(unsigned long)", "sizeof(unsigned long)"),
            ("sizeof(struct item)", "sizeof(struct item)"),
            ("sizeof(n + 1)", "sizeof(n + 1)"),
            ("sizeof(n)", "sizeof(n)"),
            // In parentheses `n` could be a type.
            ("sizeof n", "sizeof n"),
            ("sizeof n[4]", "sizeof n[4]"),
        ] {
            let expression = Expression::parse(source, HostLanguage::C).unwrap();
            assert_eq!(expression.to_string(), expected);
        }
    }

    #[test]
    fn valid_nested_fortran_expression_is_fully_typed() {
        let expression = Expression::parse(
            ".not. array(1:n:2, :)%ready .or. .false.",
            HostLanguage::Fortran,
        )
        .unwrap();
        assert!(matches!(
            expression.ast().kind,
            ExprKind::Binary {
                op: BinaryOp::LogicalOr,
                ..
            }
        ));
    }

    #[test]
    fn unsupported_or_malformed_inputs_are_hard_errors() {
        Expression::parse("sizeof(struct item)", HostLanguage::C)
            .expect("standard C sizeof(type) must be typed");
        for source in ["a @ b", "call(", "a ? b"] {
            assert!(Expression::parse(source, HostLanguage::C).is_err());
        }
    }

    #[test]
    fn display_is_canonical_and_spans_belong_to_the_source() {
        let source = "  a+b * c  ";
        let expression = Expression::parse(source, HostLanguage::C).unwrap();
        assert_eq!(expression.to_string(), "a + b * c");
        assert_eq!(expression.ast().span.slice(source).unwrap(), "a+b * c");
    }

    #[test]
    fn equality_compares_typed_grouping_not_rendered_source_text() {
        let left_grouped = Expression::parse("(a + b) * c", HostLanguage::C).unwrap();
        let right_grouped = Expression::parse("a + (b * c)", HostLanguage::C).unwrap();

        assert_ne!(left_grouped.ast(), right_grouped.ast());
        assert_ne!(left_grouped, right_grouped);
    }
}
