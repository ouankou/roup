//! Reads directives from the tokens of their lines.

#![forbid(unsafe_code)]

mod acc;
mod acc_clause;
mod argument;
mod line;
mod omp;
mod omp_clause;
mod shared;

use self::line::DirectiveLine;
use self::shared::Commas;
use crate::ast::{AccDirective, OmpDirective};
use crate::host::parser::{Parser, parse_tokens};
use crate::host::{ParseError, ParseErrorKind, TokenKind};
use crate::keyword::Keyword;
use crate::version::{HostLanguageProfile, SourceForm};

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

/// Reads an OpenACC directive with its sentinel.
pub(crate) fn parse_openacc(
    source: &str,
    form: SourceForm,
    host: HostLanguageProfile,
) -> Result<AccDirective, DirectiveError> {
    parse_directive(source, form, host, Dialect::OpenAcc, |parser| {
        parser.acc_directive()
    })
}

fn parse_directive<T>(
    source: &str,
    form: SourceForm,
    host: HostLanguageProfile,
    dialect: Dialect,
    rule: impl FnOnce(&mut Parser<'_>) -> Result<T, DirectiveError>,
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

impl Parser<'_> {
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
