//! Rules that OpenMP and OpenACC share.

use crate::ast::{AstInvariantError, OmpClauseSourceSeparator as Separator};
use crate::host::parser::Parser;
use crate::host::{Expr, ExprKind, Literal, ParseError, ParseErrorKind, TokenKind, UnaryOp};
use crate::ir::{ClauseError, ClauseItem, Expression, IntegerRange, Variable};
use crate::keyword::Keyword;
use crate::source::Span;

/// What a comma behind a clause separates
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Commas {
    Clauses,
    /// The directive is an item of a list.
    Directives,
}

impl Parser<'_> {
    /// Clauses up to a token that cannot belong to one
    pub(super) fn clauses<T>(
        &mut self,
        commas: Commas,
        mut clause: impl FnMut(&mut Self, Separator) -> Result<T, ParseError>,
    ) -> Result<Vec<T>, ParseError> {
        let mut clauses = Vec::new();
        loop {
            let separator = if commas == Commas::Clauses && self.eat(&TokenKind::Comma) {
                Separator::Comma
            } else if self.word().is_some() {
                Separator::Space
            } else {
                return Ok(clauses);
            };
            clauses.push(clause(self, separator)?);
        }
    }

    /// The number of tokens of the parentheses that follow, or 0.  They reach
    /// to the end if nothing closes them.
    pub(super) fn length_of_parentheses(&self) -> usize {
        if !self.at(&TokenKind::LeftParen) {
            return 0;
        }
        let mut depth = 0_usize;
        for (index, token) in self.rest().iter().enumerate() {
            match token.kind {
                TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace => depth += 1,
                TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => {
                    depth -= 1;
                    if depth == 0 {
                        return index + 1;
                    }
                }
                _ => {}
            }
        }
        self.rest().len()
    }

    /// The argument of a clause that does not need one
    pub(super) fn optional<T>(
        &mut self,
        has_argument: bool,
        rule: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Option<T>, ParseError> {
        has_argument.then(|| rule(self)).transpose()
    }

    /// One expression. A comma ends it.
    pub(super) fn value(&mut self) -> Result<Expression, ParseError> {
        let expression = self.assignment_expression()?;
        Ok(self.finish(expression))
    }

    /// An integer expression. A literal shows already whether it is in the
    /// range.
    pub(super) fn integer(&mut self, range: IntegerRange) -> Result<Expression, ParseError> {
        let error = self.invalid_clause(ClauseError::NotInRange(range));
        let value = self.value()?;
        let is_in_range = match known_integer(value.ast()) {
            KnownInteger::Unknown => true,
            KnownInteger::OtherType => false,
            KnownInteger::Negative => range == IntegerRange::All,
            KnownInteger::Value(value) => match range {
                IntegerRange::All | IntegerRange::NonNegative => true,
                IntegerRange::Positive => value > 0,
                IntegerRange::PowerOfTwo => value.is_power_of_two(),
            },
        };
        if is_in_range { Ok(value) } else { Err(error) }
    }

    pub(super) fn variable(&mut self) -> Result<Variable, ParseError> {
        let error = self.unexpected("variable");
        Variable::from_expression(self.value()?).map_err(|_| error)
    }

    /// A list of variables and Fortran's common blocks
    pub(super) fn variables(&mut self) -> Result<Vec<ClauseItem>, ParseError> {
        self.list(|parser| {
            let error = parser.unexpected("variable");
            match parser.clause_item()? {
                ClauseItem::Expression(_) => Err(error),
                item => Ok(item),
            }
        })
    }

    /// One of several keywords
    pub(super) fn choice<T: Copy>(
        &mut self,
        expected: &'static str,
        choices: &[(Keyword, T)],
    ) -> Result<T, ParseError> {
        let keyword = self.kind().keyword();
        let Some((_, meaning)) = choices.iter().find(|(name, _)| keyword == Some(*name)) else {
            return Err(self.unexpected(expected));
        };
        self.advance();
        Ok(*meaning)
    }

    /// Whether modifiers stand here: a colon follows, but not as a part of an
    /// expression.
    pub(super) fn at_modifiers(&self) -> bool {
        let mut depth = 0_usize;
        let mut conditions = 0_usize;
        for kind in self.kinds() {
            match kind {
                TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace => depth += 1,
                TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => {
                    let Some(outer) = depth.checked_sub(1) else {
                        return false;
                    };
                    depth = outer;
                }
                TokenKind::Semicolon if depth == 0 => return false,
                TokenKind::Question if depth == 0 => conditions += 1,
                TokenKind::Colon if depth == 0 => {
                    let Some(outer) = conditions.checked_sub(1) else {
                        return true;
                    };
                    conditions = outer;
                }
                _ => {}
            }
        }
        false
    }

    /// The keyword in front of a colon, if there is one
    pub(super) fn modifier<T: Copy>(
        &mut self,
        expected: &'static str,
        choices: &[(Keyword, T)],
    ) -> Result<Option<T>, ParseError> {
        if !self.at_modifiers() {
            return Ok(None);
        }
        let modifier = self.choice(expected, choices)?;
        self.expect(&TokenKind::Colon)?;
        Ok(Some(modifier))
    }

    /// Whether `keyword(` stands here
    pub(super) fn at_call_of(&self, keyword: Keyword) -> bool {
        self.kind().keyword() == Some(keyword) && *self.next_kind() == TokenKind::LeftParen
    }

    pub(super) fn invalid_clause(&self, error: ClauseError) -> ParseError {
        self.error(ParseErrorKind::InvalidClause(error))
    }
}

/// What an expression says about its value: only that of a literal, perhaps
/// with a sign, is known without the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KnownInteger {
    Unknown,
    OtherType,
    Negative,
    Value(u128),
}

pub(super) fn known_integer(expression: &Expr) -> KnownInteger {
    match &expression.kind {
        ExprKind::Parenthesized(inner) => known_integer(inner),
        ExprKind::Literal(Literal::Integer(integer)) => KnownInteger::Value(integer.value),
        ExprKind::Literal(_) => KnownInteger::OtherType,
        ExprKind::Unary {
            op: UnaryOp::Plus,
            operand,
        } => known_integer(operand),
        ExprKind::Unary {
            op: UnaryOp::Minus,
            operand,
        } => match known_integer(operand) {
            KnownInteger::Value(1..) => KnownInteger::Negative,
            // `-(-1)` isn't worth a look.
            KnownInteger::Negative => KnownInteger::Unknown,
            other => other,
        },
        _ => KnownInteger::Unknown,
    }
}

/// A rule of the tree that the parts of a directive or a clause break
pub(super) fn broken_rule(span: Span, error: AstInvariantError) -> ParseError {
    ParseError {
        span,
        kind: ParseErrorKind::InvalidDirective(error.message()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::parser::parse_all;
    use crate::host::{FortranArgument, SectionSemantics, Subscript};
    use crate::version::{HostLanguage, HostLanguageProfile};

    fn items(source: &str, language: HostLanguage) -> Result<Vec<ClauseItem>, ParseError> {
        let profile = HostLanguageProfile::latest(language);
        parse_all(source, profile, |parser| parser.list(Parser::clause_item))
    }

    #[test]
    fn malformed_lists_are_errors() {
        for source in [
            "",
            "a,,b",
            ",a",
            "a,",
            "f(a,b",
            "a],b",
            "f(a],b",
            r#""unterminated,a"#,
            "'unterminated,a",
        ] {
            assert!(items(source, HostLanguage::C).is_err(), "{source:?}");
        }
    }

    #[test]
    fn parses_c_array_sections() {
        let language = HostLanguage::C;
        let items = items("arr[0:N], scalar", language).unwrap();

        assert_eq!(items.len(), 2);
        match &items[0] {
            ClauseItem::Variable(var) => {
                assert_eq!(var.dimensions(), 1);
                let ExprKind::Subscript { subscript, .. } = &var.ast().kind else {
                    panic!("expected typed subscript")
                };
                let Subscript::Section(section) = subscript else {
                    panic!("expected typed section")
                };
                assert_eq!(section.semantics, SectionSemantics::CLength);
                assert!(section.lower.is_some());
                assert!(section.upper_or_length.is_some());
            }
            other => panic!("expected variable, got {other:?}"),
        }
    }

    #[test]
    fn parses_fortran_parentheses_sections() {
        let language = HostLanguage::Fortran;
        let items = items("A(1:N), B(:, :)", language).unwrap();
        assert_eq!(items.len(), 2);
        assert!(matches!(items[1], ClauseItem::Variable(_)));
    }

    #[test]
    fn malformed_item_does_not_fall_back_to_an_identifier() {
        let language = HostLanguage::C;
        assert!(items("arr[0:@]", language).is_err());
    }

    #[test]
    fn non_designator_array_base_does_not_fall_back_to_an_expression() {
        let language = HostLanguage::C;
        let items = items("make_array()[0:N]", language).unwrap();
        assert!(matches!(items.as_slice(), [ClauseItem::Expression(_)]));
    }

    #[test]
    fn commas_between_template_arguments_do_not_separate_items() {
        let language = HostLanguage::Cpp;
        for source in [
            "cache<int, float>[idx], data",
            "limit<std::pair<int,int>>, other",
            "table<std::string, std::vector<std::pair<int,int>>>::value, x",
        ] {
            let items = items(source, language).unwrap();
            assert!(matches!(
                items.as_slice(),
                [ClauseItem::Variable(_), ClauseItem::Identifier(_)]
            ));
        }
    }

    #[test]
    fn parses_nested_array_sections() {
        let language = HostLanguage::C;
        let items = items("matrix[0:N][i:j]", language).unwrap();
        assert_eq!(items.len(), 1);
        match &items[0] {
            ClauseItem::Variable(var) => {
                assert_eq!(var.dimensions(), 2);
            }
            other => panic!("expected nested array sections, got {other:?}"),
        }
    }

    #[test]
    fn handles_fortran_multi_dimensional_arrays() {
        let language = HostLanguage::Fortran;
        let items = items("field(1:n, :, 2:m:2)", language).unwrap();
        assert_eq!(items.len(), 1);
        match &items[0] {
            ClauseItem::Variable(var) => {
                assert_eq!(var.dimensions(), 3);
                let ExprKind::FortranApply { arguments, .. } = &var.ast().kind else {
                    panic!("expected Fortran designator")
                };
                let FortranArgument::Section(section) = &arguments[2] else {
                    panic!("expected section triplet")
                };
                assert!(section.stride.is_some());
            }
            other => panic!("expected Fortran multi-dimensional array, got {other:?}"),
        }
    }

    #[test]
    fn fortran_variable_contains_typed_dimensions() {
        let language = HostLanguage::Fortran;
        let items = items("val(a,b,c)", language).unwrap();
        match &items[0] {
            ClauseItem::Variable(var) => {
                assert_eq!(var.dimensions(), 3);
            }
            other => panic!("expected typed Fortran variable, got {other:?}"),
        }
    }

    #[test]
    fn split_respects_quotes() {
        let language = HostLanguage::C;
        let items = items(r#"str = "a,b,c", value"#, language).unwrap();
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn comparisons_are_not_implicitly_treated_as_cpp_templates() {
        let language = HostLanguage::Cpp;
        let items = items("a<b,c>d", language).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].to_string(), "a < b");
        assert_eq!(items[1].to_string(), "c > d");
    }

    #[test]
    fn a_qualified_name_is_part_of_an_expression() {
        // A supported qualified expression stays typed.
        let language = HostLanguage::Cpp;
        let items = items("std::value + offset", language).unwrap();
        assert_eq!(items.len(), 1);
        match &items[0] {
            ClauseItem::Expression(expr) => {
                assert_eq!(expr.to_string(), "std::value + offset");
            }
            other => panic!("expected qualified expression, got {other:?}"),
        }
    }

    #[test]
    fn handles_empty_array_sections() {
        let language = HostLanguage::C;
        let items = items("arr[:]", language).unwrap();
        assert_eq!(items.len(), 1);
        match &items[0] {
            ClauseItem::Variable(var) => assert_eq!(var.to_string(), "arr[:]"),
            other => panic!("expected variable with empty section, got {other:?}"),
        }
    }

    #[test]
    fn fortran_preserves_upper_bound_without_synthetic_reparse() {
        let language = HostLanguage::Fortran;
        let items = items("A(5:10)", language).unwrap();
        let ClauseItem::Variable(var) = &items[0] else {
            panic!("expected Fortran variable")
        };
        assert_eq!(var.to_string(), "a(5:10)");
        let ExprKind::FortranApply { arguments, .. } = &var.ast().kind else {
            panic!("expected Fortran application")
        };
        let FortranArgument::Section(section) = &arguments[0] else {
            panic!("expected section")
        };
        assert_eq!(section.semantics, SectionSemantics::FortranUpperBound);
        assert_eq!(
            section
                .lower
                .as_ref()
                .map(|expression| expression.canonical(HostLanguage::Fortran).to_string())
                .as_deref(),
            Some("5")
        );
        assert_eq!(
            section
                .upper_or_length
                .as_ref()
                .map(|expression| expression.canonical(HostLanguage::Fortran).to_string())
                .as_deref(),
            Some("10")
        );
    }

    #[test]
    fn fortran_implicit_lower_bound_remains_implicit() {
        let language = HostLanguage::Fortran;
        let items = items("A(:10)", language).unwrap();
        assert_eq!(items.len(), 1);

        let ClauseItem::Variable(var) = &items[0] else {
            panic!("expected Fortran variable")
        };
        assert_eq!(var.to_string(), "a(:10)");
    }

    #[test]
    fn c_uses_length_not_upper_bound() {
        // C: arr[5:10] means 10 elements starting at index 5
        let language = HostLanguage::C;
        let items = items("arr[5:10]", language).unwrap();
        assert_eq!(items.len(), 1);

        let ClauseItem::Variable(var) = &items[0] else {
            panic!("expected C variable")
        };
        assert_eq!(var.to_string(), "arr[5:10]");
    }

    #[test]
    fn fortran_accounts_for_stride_in_length() {
        // Fortran: A(1:10:2) means elements 1,3,5,7,9 = 5 elements
        let language = HostLanguage::Fortran;
        let items = items("A(1:10:2)", language).unwrap();
        assert_eq!(items.len(), 1);

        let ClauseItem::Variable(var) = &items[0] else {
            panic!("expected Fortran variable")
        };
        assert_eq!(var.to_string(), "a(1:10:2)");
    }

    #[test]
    fn fortran_stride_with_implicit_lower_bound() {
        // Fortran: A(:10:3) means elements 1,4,7,10 = 4 elements
        let language = HostLanguage::Fortran;
        let items = items("A(:10:3)", language).unwrap();
        assert_eq!(items.len(), 1);

        let ClauseItem::Variable(var) = &items[0] else {
            panic!("expected Fortran variable")
        };
        assert_eq!(var.to_string(), "a(:10:3)");
    }
}
