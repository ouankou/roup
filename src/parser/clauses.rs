//! Lists of clauses, which OpenMP and OpenACC write in the same way.

use crate::ast::OmpClauseSourceSeparator as Separator;
use crate::host::parser::Parser;
use crate::host::{ParseError, TokenKind};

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
}
