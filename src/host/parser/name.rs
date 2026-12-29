//! Names with scopes and template arguments.

use super::{Context, ParseError, ParseErrorKind, Parser};
use crate::host::ast::{HostLanguage, NameRoot, NameSegment, QualifiedName, TypeOrExpression};
use crate::host::lexer::TokenKind;
use crate::host::types::TypeName;
use crate::keyword::Keyword;

/// What `<` after a name can be
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum NameContext {
    /// Types are not compared, so it opens a list of template arguments.
    Type,
    /// It can also mean "less than".
    Expression,
}

impl Parser<'_> {
    /// The name of a type, a function or a variable, on its own.
    pub(crate) fn name(&mut self) -> Result<QualifiedName, ParseError> {
        self.qualified_name(NameContext::Type)
    }

    pub(super) fn qualified_name(
        &mut self,
        context: NameContext,
    ) -> Result<QualifiedName, ParseError> {
        let root = self.name_root()?;
        self.name_from(root, context)
    }

    pub(super) fn name_from(
        &mut self,
        root: NameRoot,
        context: NameContext,
    ) -> Result<QualifiedName, ParseError> {
        let is_dependent = matches!(root, NameRoot::Decltype(_));
        let mut segments = vec![self.name_segment(context, is_dependent)?];
        // `C::*` declares a pointer to a member.
        while !matches!(self.next_kind(), TokenKind::Star) && self.eat_scope()? {
            segments.push(self.name_segment(context, true)?);
        }
        Ok(QualifiedName { root, segments })
    }

    fn name_root(&mut self) -> Result<NameRoot, ParseError> {
        Ok(if self.eat_scope()? {
            NameRoot::Global
        } else if self.at_reserved(Keyword::Decltype) {
            self.advance();
            let operand = Box::new(self.parenthesized(Self::expression)?);
            self.expect(&TokenKind::Scope)?;
            NameRoot::Decltype(operand)
        } else {
            NameRoot::Local
        })
    }

    /// The name after `.` or `->`
    pub(super) fn member_name(&mut self) -> Result<QualifiedName, ParseError> {
        let mut segments = vec![self.name_segment(NameContext::Expression, true)?];
        while self.eat_scope()? {
            segments.push(self.name_segment(NameContext::Expression, true)?);
        }
        Ok(QualifiedName {
            root: NameRoot::Local,
            segments,
        })
    }

    /// The scope before `operator` and that word, or nothing if the name is an
    /// ordinary one.
    pub(crate) fn scope_of_operator(
        &mut self,
    ) -> Result<Option<(NameRoot, Vec<NameSegment>)>, ParseError> {
        if self.language != HostLanguage::Cpp {
            return Ok(None);
        }
        let start = self.place;
        let root = self.name_root()?;
        let mut scope = Vec::new();
        while !self.at_reserved(Keyword::Operator) {
            if self.kind().name().is_some() {
                scope.push(self.name_segment(NameContext::Type, !scope.is_empty())?);
                if self.eat_scope()? {
                    continue;
                }
            }
            self.place = start;
            return Ok(None);
        }
        self.advance();
        Ok(Some((root, scope)))
    }

    fn eat_scope(&mut self) -> Result<bool, ParseError> {
        if self.at(&TokenKind::Scope) && self.language != HostLanguage::Cpp {
            return Err(self.error(ParseErrorKind::UnsupportedConstruct(
                "qualified names are available only in C++",
            )));
        }
        Ok(self.eat(&TokenKind::Scope))
    }

    fn name_segment(
        &mut self,
        context: NameContext,
        is_member: bool,
    ) -> Result<NameSegment, ParseError> {
        let has_template_keyword =
            is_member && self.language == HostLanguage::Cpp && self.at_reserved(Keyword::Template);
        if has_template_keyword {
            self.advance();
        }
        let identifier = self.identifier("identifier")?;
        let template_arguments = if has_template_keyword {
            Some(self.template_arguments()?)
        } else if self.language != HostLanguage::Cpp || !self.at(&TokenKind::Less) {
            None
        } else if context == NameContext::Type {
            Some(self.template_arguments()?)
        } else {
            self.template_arguments_of_expression()?
        };
        Ok(NameSegment {
            has_template_keyword,
            identifier,
            template_arguments,
        })
    }

    /// The template arguments of a name in an expression, or nothing if the `<`
    /// there compares.
    ///
    /// Without name lookup, `a<b>(c)` and `a < b > (c)` are the same tokens.
    /// The spaces around them tell what was meant.
    fn template_arguments_of_expression(
        &mut self,
    ) -> Result<Option<Vec<TypeOrExpression>>, ParseError> {
        if !self.template_arguments_can_end() {
            return Ok(None);
        }
        let start = self.place;
        let is_tight = start.previous.end_byte() == self.span().start_byte();
        let arguments = match self.template_arguments() {
            Ok(arguments) => arguments,
            Err(error) if error.kind == ParseErrorKind::NestingLimitExceeded => return Err(error),
            Err(_) => {
                self.place = start;
                return Ok(None);
            }
        };
        let is_template = match self.kind() {
            // They start an operand, so `>` was an operator before it.
            _ if self.at_operand() => false,
            TokenKind::PlusPlus | TokenKind::MinusMinus => false,
            TokenKind::Plus | TokenKind::Minus | TokenKind::Star | TokenKind::Ampersand => is_tight,
            TokenKind::LeftParen => {
                is_tight || self.place.previous.end_byte() == self.span().start_byte()
            }
            _ => true,
        };
        if !is_template {
            self.place = start;
        }
        Ok(is_template.then_some(arguments))
    }

    /// Whether a `>` follows that is not in other brackets than the `<` here.
    fn template_arguments_can_end(&self) -> bool {
        let mut depth = 0usize;
        for token in &self.tokens[self.place.cursor..] {
            match token.kind {
                TokenKind::LeftParen | TokenKind::LeftBracket => depth += 1,
                TokenKind::RightParen | TokenKind::RightBracket if depth == 0 => return false,
                TokenKind::RightParen | TokenKind::RightBracket => depth -= 1,
                TokenKind::Greater | TokenKind::ShiftRight if depth == 0 => return true,
                _ => {}
            }
        }
        false
    }

    /// The type in `static_cast<T>`
    pub(super) fn type_in_angle_brackets(&mut self) -> Result<TypeName, ParseError> {
        self.expect(&TokenKind::Less)?;
        let is_nested = std::mem::replace(&mut self.in_template_arguments, true);
        let type_name = self.type_name();
        self.in_template_arguments = is_nested;
        let type_name = type_name?;
        self.expect(&TokenKind::Greater)?;
        Ok(type_name)
    }

    fn template_arguments(&mut self) -> Result<Vec<TypeOrExpression>, ParseError> {
        let is_nested = self.in_template_arguments;
        let context = Context::TemplateArgument { is_nested };
        self.expect(&TokenKind::Less)?;
        self.in_template_arguments = true;
        let is_empty = self.at(&TokenKind::Greater) || is_nested && self.at(&TokenKind::ShiftRight);
        let arguments = if is_empty {
            Ok(Vec::new())
        } else {
            self.nested(|parser| parser.list(|parser| parser.type_or_expression(context)))
        };
        self.in_template_arguments = is_nested;
        let arguments = arguments?;
        if self.at(&TokenKind::ShiftRight) {
            self.split_shift();
        } else {
            self.expect(&TokenKind::Greater)?;
        }
        Ok(arguments)
    }
}
