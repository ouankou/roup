#![forbid(unsafe_code)]

mod argument;
pub(crate) mod ast_builder;
pub(crate) mod clause;
mod clauses;
mod directive;
pub(crate) mod directive_kind;
mod line;
mod omp;
mod omp_clause;
pub(crate) mod openacc;
pub(crate) mod semantic;

pub(crate) use ast_builder::AstBuildError;

pub(crate) use clause::{ClauseName, ClauseRegistry, ClauseRegistryBuilder, ClauseRule};
pub(crate) use directive::{
    Directive, DirectiveRegistry, DirectiveRegistryBuilder, LocatedDirective,
};

use self::clauses::Commas;
use self::line::DirectiveLine;
use super::lexer::{self, Language};
use crate::ast::{AccDirective, OmpDirective};
use crate::host::parser::parse_tokens;
use crate::host::{ParseError, ParseErrorKind, TokenKind};
use crate::ir::ParserConfig;
use crate::keyword::Keyword;
use crate::version::{HostLanguageProfile, SourceForm};
use nom::{IResult, Parser as _};

/// The part of a directive that cannot be read
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// The lines, the tokens or the sentinel
    Line,
    Name,
    Arguments,
    Clauses,
    /// What follows the directive
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DirectiveError {
    pub(crate) part: Part,
    pub(crate) error: ParseError,
}

impl DirectiveError {
    const fn new(part: Part, error: ParseError) -> Self {
        Self { part, error }
    }
}

impl From<ParseError> for DirectiveError {
    fn from(error: ParseError) -> Self {
        Self::new(Part::End, error)
    }
}

impl From<DirectiveError> for ParseError {
    fn from(error: DirectiveError) -> Self {
        error.error
    }
}

/// Reads an OpenMP directive with its sentinel.
pub(crate) fn parse_openmp(
    source: &str,
    form: SourceForm,
    host: HostLanguageProfile,
) -> Result<OmpDirective, DirectiveError> {
    parse_directive(source, form, host, Dialect::OpenMp, |parser| {
        parser.omp_directive(Commas::Clauses)
    })
}

fn parse_directive<T>(
    source: &str,
    form: SourceForm,
    host: HostLanguageProfile,
    dialect: Dialect,
    rule: impl FnOnce(&mut crate::host::parser::Parser<'_>) -> Result<T, DirectiveError>,
) -> Result<T, DirectiveError> {
    let line_error = |error| DirectiveError::new(Part::Line, error);
    let line = DirectiveLine::new(source, form, dialect).map_err(line_error)?;
    let tokens = line
        .lexer(host)
        .tokenize()
        .map_err(|error| line_error(error.into()))?;
    parse_tokens(&tokens, host, |parser| {
        if form == SourceForm::Pragma {
            parser.introducer(dialect).map_err(line_error)?;
        }
        rule(parser)
    })
}

impl crate::host::parser::Parser<'_> {
    /// `#pragma omp`
    fn introducer(&mut self, dialect: Dialect) -> Result<(), ParseError> {
        let error = self.error(ParseErrorKind::NoSentinel);
        if !self.eat(&TokenKind::Hash) {
            return Err(error);
        }
        for expected in [Keyword::Pragma, dialect.keyword()] {
            if self.kind().keyword() != Some(expected) {
                return Err(error);
            }
            self.advance();
        }
        Ok(())
    }
}

pub(crate) struct Parser {
    clause_registry: ClauseRegistry,
    directive_registry: DirectiveRegistry,
    language: Language,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dialect {
    OpenMp,
    OpenAcc,
}

impl Dialect {
    const ALL: [Self; 2] = [Self::OpenMp, Self::OpenAcc];

    const fn keyword(self) -> Keyword {
        match self {
            Self::OpenMp => Keyword::Omp,
            Self::OpenAcc => Keyword::Acc,
        }
    }
}

impl Parser {
    pub(crate) fn new(
        directive_registry: DirectiveRegistry,
        clause_registry: ClauseRegistry,
        language: Language,
    ) -> Self {
        Self {
            clause_registry,
            directive_registry,
            language,
        }
    }

    pub(crate) fn with_language(mut self, language: Language) -> Self {
        self.language = language;

        // Enable case-insensitive matching for Fortran
        // C language uses default case-sensitive matching (no changes needed)
        if matches!(language, Language::FortranFree | Language::FortranFixed) {
            self.directive_registry = self.directive_registry.with_case_insensitive(true);
            self.clause_registry = self.clause_registry.with_case_insensitive(true);
        }

        self
    }

    fn skip_trivia<'a>(&self, input: &'a str) -> IResult<&'a str, &'a str> {
        match self.language {
            Language::C => lexer::skip_space_and_comments(input),
            Language::FortranFree | Language::FortranFixed => {
                lexer::skip_fortran_space_and_comments(input)
            }
        }
    }

    pub(crate) fn parse<'a>(&self, input: &'a str) -> IResult<&'a str, LocatedDirective<'a>> {
        // IMPORTANT: ROUP normalizes continuation markers before parsing
        //
        // Supported continuation forms:
        // - C / C++: trailing backslash (`\`) merges the next line
        // - Fortran: trailing `&` with optional sentinel on the following line
        //
        // The lexer collapses these continuations into a single logical line so the
        // directive and clause registries operate on canonical whitespace.

        if let Err(offset) = lexer::validate_logical_line(input, self.language, "acc") {
            return Err(nom::Err::Failure(nom::error::Error::new(
                &input[offset..],
                nom::error::ErrorKind::Verify,
            )));
        }

        let input = match self.language {
            Language::C => {
                let (input, _) = (
                    lexer::lex_pragma,
                    lexer::skip_space1_and_comments,
                    |i| lexer::lex_dialect_keyword(i, "acc"),
                    lexer::skip_space1_and_comments,
                )
                    .parse(input)?;
                input
            }
            Language::FortranFree => {
                let (input, _) = (
                    |i| lexer::lex_fortran_free_sentinel_with_prefix(i, "acc"),
                    lexer::skip_fortran_space1_and_comments,
                )
                    .parse(input)?;

                input
            }
            Language::FortranFixed => {
                let (input, _) = (
                    |i| lexer::lex_fortran_fixed_sentinel_with_prefix(i, "acc"),
                    lexer::skip_fortran_space1_and_comments,
                )
                    .parse(input)?;

                input
            }
        };
        self.directive_registry.parse(input, &self.clause_registry)
    }

    pub(crate) fn parse_ast(
        &self,
        input: &str,
        parser_config: &ParserConfig,
    ) -> Result<AccDirective, AstBuildError> {
        let logical = lexer::LogicalSource::new(input, self.language, "acc")
            .map_err(|error| AstBuildError::ParseFailure(error.to_string()))?;
        let (rest, directive) = self
            .parse(logical.text())
            .map_err(|err| AstBuildError::ParseFailure(format!("{err:?}")))?;

        // Reject trailing tokens once a directive has been parsed to prevent
        // accidentally accepting malformed pragmas like "safelen" (missing
        // parentheses) or bare branch hints with leftover text.
        let rest = self
            .skip_trivia(rest)
            .map(|(remaining, _)| remaining)
            .map_err(|error| AstBuildError::ParseFailure(format!("{error:?}")))?;
        let trimmed_rest = rest.trim();
        if !trimmed_rest.is_empty() {
            return Err(AstBuildError::ParseFailure(format!(
                "unexpected trailing tokens: {trimmed_rest:?}"
            )));
        }

        ast_builder::build_acc_directive(&directive, parser_config, &logical)
    }
}
