//! One parser for the names, types and expressions of the host language.
//!
//! It reads the lexer's tokens from left to right and never looks at the text
//! of the source. Where C++ needs name lookup to tell two readings apart, the
//! parser goes back in the tokens and tries both.

mod c_type;
mod expression;
mod fortran_type;
mod initializer;
mod name;

use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::ops::Range;

use super::ast::{
    ConstructorArguments, Expr, ExprKind, HostLanguage, Identifier, TypeOrExpression,
};
use super::lexer::{LexError, LexErrorKind, Lexer, Token, TokenKind, Word};
use super::types::{TypeName, TypeNameKind};
use crate::ir::{ClauseError, MAX_STRUCTURAL_NESTING_DEPTH};
use crate::keyword::Keyword;
use crate::source::Span;
use crate::version::HostLanguageProfile;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub span: Span,
    pub kind: ParseErrorKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseErrorKind {
    Lexical(LexErrorKind),
    UnexpectedToken {
        expected: &'static str,
        found: Found,
    },
    TrailingToken(Found),
    EmptySubscript,
    TooManySectionColons,
    InvalidAssignmentTarget,
    InvalidIncrementTarget,
    InvalidType(TypeError),
    UnsupportedConstruct(&'static str),
    NotAvailableInProfile(&'static str),
    InvalidClause(ClauseError),
    /// The parts of a directive do not fit together.
    InvalidDirective(&'static str),
    /// A directive, or a line that continues one, does not start as it has to.
    NoSentinel,
    /// More text follows on a line that does not belong to the directive.
    LineNotContinued,
    NestingLimitExceeded,
}

/// The token that an error is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Word(Identifier),
    /// The kind of a token that is no word
    Other(&'static str),
}

/// Why the words and operators of a type do not form one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypeError {
    ConflictingSpecifiers,
    RepeatedQualifier,
    QualifiedAtomic,
    PointerToReference,
    ReferenceToReference,
    ReferenceToVoid,
    ArrayOfReferences,
    ArrayOfFunctions,
    ArrayOfVoid,
    ArrayOfUnboundedArrays,
    FunctionReturnsArray,
    FunctionReturnsFunction,
    VoidParameter,
    UnqualifiedTypename,
}

impl fmt::Display for TypeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::ConflictingSpecifiers => "type specifiers contradict each other",
            Self::RepeatedQualifier => "a qualifier is repeated",
            Self::QualifiedAtomic => {
                "`_Atomic` cannot apply to a qualified type, an array or a function"
            }
            Self::PointerToReference => "a pointer cannot point to a reference",
            Self::ReferenceToReference => "a reference cannot refer to a reference",
            Self::ReferenceToVoid => "a reference cannot refer to `void`",
            Self::ArrayOfReferences => "an array cannot have references as elements",
            Self::ArrayOfFunctions => "an array cannot have functions as elements",
            Self::ArrayOfVoid => "an array cannot have `void` as element type",
            Self::ArrayOfUnboundedArrays => "only the first bound of an array can be left out",
            Self::FunctionReturnsArray => "a function cannot return an array",
            Self::FunctionReturnsFunction => "a function cannot return a function",
            Self::VoidParameter => "a parameter cannot have type `void`",
            Self::UnqualifiedTypename => "`typename` needs a qualified name",
        })
    }
}

impl From<&TokenKind> for Found {
    fn from(token: &TokenKind) -> Self {
        match token {
            TokenKind::Word(word) => Self::Word(word.identifier().clone()),
            token => Self::Other(token.description()),
        }
    }
}

impl fmt::Display for Found {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Word(word) => write!(f, "`{word}`"),
            Self::Other(kind) => f.write_str(kind),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            ParseErrorKind::Lexical(error) => error.fmt(f),
            ParseErrorKind::UnexpectedToken { expected, found } => {
                write!(f, "expected {expected}, found {found}")
            }
            ParseErrorKind::TrailingToken(found) => {
                write!(f, "unexpected trailing token {found}")
            }
            ParseErrorKind::EmptySubscript => f.write_str("subscript cannot be empty"),
            ParseErrorKind::TooManySectionColons => {
                f.write_str("array section has more than two colon separators")
            }
            ParseErrorKind::InvalidAssignmentTarget => {
                f.write_str("left side of assignment is not assignable")
            }
            ParseErrorKind::InvalidIncrementTarget => {
                f.write_str("increment/decrement operand is not assignable")
            }
            ParseErrorKind::InvalidType(error) => write!(f, "invalid type: {error}"),
            ParseErrorKind::UnsupportedConstruct(feature) => {
                write!(f, "unsupported expression construct: {feature}")
            }
            ParseErrorKind::NotAvailableInProfile(feature) => {
                write!(
                    f,
                    "{feature} is not available in the configured host language standard"
                )
            }
            ParseErrorKind::InvalidClause(error) => error.fmt(f),
            ParseErrorKind::InvalidDirective(reason) => f.write_str(reason),
            ParseErrorKind::NoSentinel => f.write_str("expected the sentinel of a directive"),
            ParseErrorKind::LineNotContinued => {
                f.write_str("the line before this one does not continue the directive")
            }
            ParseErrorKind::NestingLimitExceeded => f.write_str("nesting limit exceeded"),
        }
    }
}

impl std::error::Error for ParseError {}

impl From<LexError> for ParseError {
    fn from(error: LexError) -> Self {
        Self {
            span: error.span,
            kind: ParseErrorKind::Lexical(error.kind),
        }
    }
}

pub fn parse_expression(source: &str, language: HostLanguage) -> Result<Expr, ParseError> {
    parse_expression_with_profile(source, HostLanguageProfile::latest(language))
}

pub fn parse_expression_with_profile(
    source: &str,
    profile: HostLanguageProfile,
) -> Result<Expr, ParseError> {
    parse_all(source, profile, |parser| parser.expression())
}

impl TypeName {
    /// Parse one type under the latest standard of the language.
    pub fn parse(source: &str, language: HostLanguage) -> Result<Self, ParseError> {
        Self::parse_with_profile(source, HostLanguageProfile::latest(language))
    }

    /// Parse one type under an exact standard.
    pub fn parse_with_profile(
        source: &str,
        profile: HostLanguageProfile,
    ) -> Result<Self, ParseError> {
        parse_all(source, profile, |parser| parser.type_name())
    }
}

/// Applies one rule of the parser to a whole source.
pub(crate) fn parse_all<T>(
    source: &str,
    profile: HostLanguageProfile,
    rule: impl FnOnce(&mut Parser<'_>) -> Result<T, ParseError>,
) -> Result<T, ParseError> {
    let tokens = Lexer::with_profile(source, profile).tokenize()?;
    parse_tokens(&tokens, profile, rule)
}

/// Applies one rule of the parser to all tokens. The last one is
/// [`TokenKind::End`].
pub(crate) fn parse_tokens<T, E: From<ParseError>>(
    tokens: &[Token],
    profile: HostLanguageProfile,
    rule: impl FnOnce(&mut Parser<'_>) -> Result<T, E>,
) -> Result<T, E> {
    let mut parser = Parser::new(tokens, profile);
    let result = rule(&mut parser)?;
    parser.expect_end()?;
    Ok(result)
}

/// The rest of a `>>` whose first character closed a list of template arguments
static GREATER: TokenKind = TokenKind::Greater;

pub(crate) struct Parser<'t> {
    /// Behind them is [`TokenKind::End`], which is never consumed.
    tokens: &'t [Token],
    /// Tokens that no rule sees
    hidden: Range<usize>,
    profile: HostLanguageProfile,
    language: HostLanguage,
    place: Place,
    /// Whether `>` closes a list instead of comparing
    in_template_arguments: bool,
    depth: u16,
    /// The same for directives and properties inside others
    structure_depth: u16,
    /// How deep trees with two readings nest in what was parsed last
    ambiguity: u16,
    /// What [`Self::type_or_expression`] found where
    operands: Memory<Context, TypeOrExpression>,
    /// The same for [`Self::parentheses`], which reads `>` as
    /// [`Self::in_template_arguments`] tells
    parentheses: Memory<bool, ExprKind>,
}

/// How far the parser has read
#[derive(Debug, Clone, Copy)]
struct Place {
    cursor: usize,
    /// Whether the first character of the `>>` at the cursor is consumed
    is_split: bool,
    /// The token that was consumed last
    previous: Span,
}

/// Where a type or an expression is
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Context {
    Parentheses,
    TemplateArgument {
        /// Whether the list is itself a part of a template argument
        is_nested: bool,
    },
}

/// What a rule made of the tokens at some place. Going back would otherwise
/// parse nested ones over and over again.
#[derive(Clone)]
struct Parsed<T> {
    result: Result<T, ParseError>,
    place: Place,
    ambiguity: u16,
}

type Memory<K, T> = HashMap<(usize, K), Parsed<T>>;

impl<'t> Parser<'t> {
    /// Each level takes several frames of the stack, so this is low enough for
    /// small ones.
    const MAX_DEPTH: u16 = 64;
    /// Each level can double the size of the tree.
    const MAX_AMBIGUITY: u16 = 6;

    fn new(tokens: &'t [Token], profile: HostLanguageProfile) -> Self {
        Self {
            tokens,
            hidden: 0..0,
            profile,
            language: profile.language(),
            place: Place {
                cursor: 0,
                is_split: false,
                previous: tokens[0].span,
            },
            in_template_arguments: false,
            depth: 0,
            structure_depth: 0,
            ambiguity: 0,
            operands: HashMap::new(),
            parentheses: HashMap::new(),
        }
    }

    pub(crate) const fn profile(&self) -> HostLanguageProfile {
        self.profile
    }

    pub(crate) const fn language(&self) -> HostLanguage {
        self.language
    }

    pub(crate) fn type_name(&mut self) -> Result<TypeName, ParseError> {
        let start = self.span();
        let kind = self.nested(|parser| {
            Ok(match parser.language {
                HostLanguage::C | HostLanguage::Cpp => TypeNameKind::C(parser.c_type()?),
                HostLanguage::Fortran => TypeNameKind::Fortran(parser.fortran_type()?),
            })
        })?;
        Ok(TypeName::new(self.through(start), self.profile, kind))
    }

    /// A type and the name of a variable behind it: `T name`, or `T :: name` in
    /// Fortran. The variable cannot be an array or a function.
    pub(crate) fn declaration(&mut self) -> Result<(TypeName, Identifier), ParseError> {
        let start = self.span();
        let kind = match self.language {
            HostLanguage::C | HostLanguage::Cpp => TypeNameKind::C(self.c_type_of_variable()?),
            HostLanguage::Fortran => TypeNameKind::Fortran(self.fortran_type()?),
        };
        let type_name = TypeName::new(self.through(start), self.profile, kind);
        if self.language == HostLanguage::Fortran {
            self.double_colon()?;
        }
        Ok((type_name, self.identifier("variable name")?))
    }

    /// Whether a word with a colon behind it follows
    pub(crate) fn at_label(&self) -> bool {
        let next = self.behind(self.place.cursor);
        self.word().is_some()
            && *self.next_kind() == TokenKind::Colon
            && !self.is_double_colon(next)
    }

    /// One or more items with commas between them.
    pub(crate) fn list<T>(
        &mut self,
        mut item: impl FnMut(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Vec<T>, ParseError> {
        let mut items = vec![item(self)?];
        while self.eat(&TokenKind::Comma) {
            items.push(item(self)?);
        }
        Ok(items)
    }

    /// The operand of `sizeof` or `typeof`, or a template argument.
    fn type_or_expression(&mut self, context: Context) -> Result<TypeOrExpression, ParseError> {
        self.once(
            context,
            |parser| &mut parser.operands,
            |parser| parser.read_type_or_expression(context),
        )
    }

    /// Applies a rule, or returns what it made of the tokens here before.
    fn once<K: Eq + Hash, T: Clone>(
        &mut self,
        key: K,
        memory: impl Fn(&mut Self) -> &mut Memory<K, T>,
        rule: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        let key = (self.place.cursor, key);
        if let Some(parsed) = memory(self).get(&key).cloned() {
            self.place = parsed.place;
            self.ambiguity = self.ambiguity.max(parsed.ambiguity);
            return parsed.result;
        }
        let outer = std::mem::take(&mut self.ambiguity);
        let result = rule(self);
        let parsed = Parsed {
            result: result.clone(),
            place: self.place,
            ambiguity: self.ambiguity,
        };
        memory(self).insert(key, parsed);
        self.ambiguity = self.ambiguity.max(outer);
        result
    }

    fn read_type_or_expression(
        &mut self,
        context: Context,
    ) -> Result<TypeOrExpression, ParseError> {
        if let Ok(name) = self.attempt(context, Self::name)? {
            return Ok(TypeOrExpression::Name(name));
        }
        let start = self.place;
        let type_name = self.attempt(context, |parser| Ok(Box::new(parser.type_name()?)))?;
        let end = self.place;
        self.place = start;
        let expression = self.attempt(context, |parser| {
            Ok(Box::new(match context {
                Context::Parentheses => parser.expression()?,
                Context::TemplateArgument { .. } => parser.constant_expression()?,
            }))
        })?;
        match (type_name, expression) {
            // The language takes `int()` for a function type there.
            (Ok(type_name), Ok(expression)) if names_only_types(&expression) => {
                Ok(TypeOrExpression::Type(type_name))
            }
            (Ok(type_name), Ok(expression)) => {
                self.ambiguity += 1;
                if self.ambiguity > Self::MAX_AMBIGUITY {
                    return Err(self.error(ParseErrorKind::NestingLimitExceeded));
                }
                Ok(TypeOrExpression::Ambiguous {
                    type_name,
                    expression,
                })
            }
            (Ok(type_name), Err(_)) => {
                self.place = end;
                Ok(TypeOrExpression::Type(type_name))
            }
            (Err(_), Ok(expression)) => Ok(TypeOrExpression::Expression(expression)),
            // The reading that got further is the one that was meant.
            (Err(error), Err(other)) if error.span.start_byte() > other.span.start_byte() => {
                Err(error)
            }
            (Err(_), Err(error)) => Err(error),
        }
    }

    fn at_end_of(&self, context: Context) -> bool {
        match (context, self.kind()) {
            (Context::Parentheses, kind) => *kind == TokenKind::RightParen,
            (Context::TemplateArgument { .. }, TokenKind::Comma | TokenKind::Greater) => true,
            // `>>` closes two lists only if there is another one around this one.
            (Context::TemplateArgument { is_nested }, TokenKind::ShiftRight) => is_nested,
            _ => false,
        }
    }

    /// Tries a rule. If it fails or stops before the end, the parser goes back
    /// to where it was. Too deep a nesting is an error of the whole input.
    fn attempt<T>(
        &mut self,
        context: Context,
        rule: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Result<T, ParseError>, ParseError> {
        let start = self.place;
        let error = match rule(self) {
            Ok(result) if self.at_end_of(context) => return Ok(Ok(result)),
            Ok(_) => self.error(ParseErrorKind::TrailingToken(self.kind().into())),
            Err(error) if error.kind == ParseErrorKind::NestingLimitExceeded => return Err(error),
            Err(error) => error,
        };
        self.place = start;
        Ok(Err(error))
    }

    /// What a rule finds here. The parser stays where it is.
    pub(crate) fn look_ahead<T>(&mut self, rule: impl FnOnce(&mut Self) -> T) -> T {
        let start = self.place;
        let result = rule(self);
        self.place = start;
        result
    }

    /// Applies a rule one level deeper.
    pub(crate) fn nested<T>(
        &mut self,
        rule: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        if self.depth == Self::MAX_DEPTH {
            return Err(self.error(ParseErrorKind::NestingLimitExceeded));
        }
        self.depth += 1;
        let result = rule(self);
        self.depth -= 1;
        result
    }

    /// Something that can contain others of its kind and that the tree limits
    /// in depth
    pub(crate) fn nested_structure<T>(
        &mut self,
        rule: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        if self.structure_depth == MAX_STRUCTURAL_NESTING_DEPTH {
            return Err(self.error(ParseErrorKind::NestingLimitExceeded));
        }
        self.structure_depth += 1;
        let result = rule(self);
        self.structure_depth -= 1;
        result
    }

    pub(crate) fn parenthesized<T>(
        &mut self,
        rule: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        self.enclosed(&TokenKind::LeftParen, rule, &TokenKind::RightParen)
    }

    pub(crate) fn bracketed<T>(
        &mut self,
        rule: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        self.enclosed(&TokenKind::LeftBracket, rule, &TokenKind::RightBracket)
    }

    pub(crate) fn braced<T>(
        &mut self,
        rule: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        self.enclosed(&TokenKind::LeftBrace, rule, &TokenKind::RightBrace)
    }

    /// Something between delimiters, where `>` compares again.
    fn enclosed<T>(
        &mut self,
        open: &TokenKind,
        rule: impl FnOnce(&mut Self) -> Result<T, ParseError>,
        close: &TokenKind,
    ) -> Result<T, ParseError> {
        self.expect(open)?;
        let outer = std::mem::replace(&mut self.in_template_arguments, false);
        let result = rule(self);
        self.in_template_arguments = outer;
        let result = result?;
        self.expect(close)?;
        Ok(result)
    }

    pub(crate) fn kind(&self) -> &'t TokenKind {
        if self.place.is_split {
            &GREATER
        } else {
            self.kind_at(self.place.cursor)
        }
    }

    fn kind_at(&self, cursor: usize) -> &'t TokenKind {
        self.tokens
            .get(cursor)
            .map_or(&TokenKind::End, |token| &token.kind)
    }

    /// The token behind another one
    fn behind(&self, cursor: usize) -> usize {
        let next = cursor + 1;
        if self.hidden.contains(&next) {
            self.hidden.end
        } else {
            next
        }
    }

    /// The kind of the token after the current one
    pub(crate) fn next_kind(&self) -> &'t TokenKind {
        self.kind_at(self.behind(self.place.cursor))
    }

    /// The kinds of the tokens from the current one on
    pub(crate) fn kinds(&self) -> impl Iterator<Item = &'t TokenKind> + use<'t> {
        let hidden = self.hidden.clone();
        self.tokens
            .iter()
            .enumerate()
            .skip(self.place.cursor)
            .filter(move |(cursor, _)| !hidden.contains(cursor))
            .map(|(_, token)| &token.kind)
    }

    /// The tokens from the current one on
    pub(crate) fn rest(&self) -> &'t [Token] {
        &self.tokens[self.place.cursor..]
    }

    /// Lets a rule read the next tokens as if there were no others, and
    /// without the `hidden` ones.  Both count from the current token.
    pub(crate) fn within<T>(
        &mut self,
        length: usize,
        hidden: Range<usize>,
        rule: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        let start = self.place.cursor;
        let end = start + length;
        let tokens = self.tokens;
        self.tokens = &tokens[..end];
        let hidden = start + hidden.start..start + hidden.end;
        if hidden.contains(&start) {
            self.place.cursor = hidden.end;
        }
        let outer = std::mem::replace(&mut self.hidden, hidden);
        let result = rule(self).and_then(|result| {
            self.expect_end()?;
            Ok(result)
        });
        self.tokens = tokens;
        self.hidden = outer;
        if self.hidden.contains(&self.place.cursor) {
            self.place.cursor = self.hidden.end;
        }
        result
    }

    fn expect_end(&self) -> Result<(), ParseError> {
        if self.at(&TokenKind::End) {
            Ok(())
        } else {
            Err(self.error(ParseErrorKind::TrailingToken(self.kind().into())))
        }
    }

    pub(crate) fn span(&self) -> Span {
        let Some(token) = self.tokens.get(self.place.cursor) else {
            return self.place.previous;
        };
        let span = token.span;
        if self.place.is_split {
            span.split_after_first().1
        } else {
            span
        }
    }

    /// From a token that was current to the one that was consumed last
    pub(crate) fn through(&self, start: Span) -> Span {
        start.through(self.place.previous)
    }

    pub(crate) fn at(&self, kind: &TokenKind) -> bool {
        self.kind() == kind
    }

    pub(crate) fn word(&self) -> Option<&'t Word> {
        match self.kind() {
            TokenKind::Word(word) => Some(word),
            _ => None,
        }
    }

    /// Whether the token is a keyword that the host language reserves.
    fn at_reserved(&self, keyword: Keyword) -> bool {
        self.word()
            .is_some_and(|word| word.is_reserved() && word.keyword() == Some(keyword))
    }

    pub(crate) fn advance(&mut self) {
        if !self.at(&TokenKind::End) {
            self.place = Place {
                cursor: self.behind(self.place.cursor),
                is_split: false,
                previous: self.span(),
            };
        }
    }

    /// Consumes several tokens.
    pub(crate) fn skip(&mut self, count: usize) {
        for _ in 0..count {
            self.advance();
        }
    }

    /// Consumes the first character of `>>`.
    fn split_shift(&mut self) {
        self.place.previous = self.span().split_after_first().0;
        self.place.is_split = true;
    }

    pub(crate) fn eat(&mut self, kind: &TokenKind) -> bool {
        let found = self.at(kind);
        if found {
            self.advance();
        }
        found
    }

    pub(crate) fn expect(&mut self, kind: &TokenKind) -> Result<(), ParseError> {
        if self.eat(kind) {
            Ok(())
        } else {
            Err(self.unexpected(kind.description()))
        }
    }

    pub(crate) fn identifier(&mut self, expected: &'static str) -> Result<Identifier, ParseError> {
        let Some(name) = self.kind().name() else {
            return Err(self.unexpected(expected));
        };
        self.advance();
        Ok(name.clone())
    }

    pub(crate) fn error(&self, kind: ParseErrorKind) -> ParseError {
        ParseError {
            span: self.span(),
            kind,
        }
    }

    pub(crate) fn unexpected(&self, expected: &'static str) -> ParseError {
        self.error(ParseErrorKind::UnexpectedToken {
            expected,
            found: self.kind().into(),
        })
    }
}

/// Whether an expression such as `int(int())` consists of nothing but types.
fn names_only_types(expression: &Expr) -> bool {
    match &expression.kind {
        ExprKind::Construct {
            arguments: ConstructorArguments::Parenthesized(arguments),
            ..
        } => arguments.iter().all(names_only_types),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
