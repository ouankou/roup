//! Reductions and inductions.

use super::{ClauseError, OmpClauseKind, ParseError, Parser};
use crate::host::TokenKind;
use crate::ir::{OmpClausePayload, OmpInductionModifier, OriginalSharing, ReductionModifier};
use crate::keyword::Keyword;

impl Parser<'_> {
    /// `[modifiers,] identifier : list`. Only `reduction` has modifiers.
    pub(super) fn reduction(
        &mut self,
        kind: OmpClauseKind,
    ) -> Result<OmpClausePayload, ParseError> {
        let mut modifiers = Vec::new();
        if kind == OmpClauseKind::Reduction {
            while let Some(modifier) = self.reduction_modifier()? {
                modifiers.push(modifier);
                self.expect(&TokenKind::Comma)?;
            }
        }
        let operator = self.reduction_identifier()?;
        self.expect(&TokenKind::Colon)?;
        Ok(OmpClausePayload::Reduction {
            kind,
            modifiers,
            operator,
            items: self.variables()?,
        })
    }

    /// A modifier. Without a comma behind it, the word is a name.
    fn reduction_modifier(&mut self) -> Result<Option<ReductionModifier>, ParseError> {
        if self.at_call_of(Keyword::Original) {
            self.advance();
            let sharing = self.parenthesized(|parser| {
                parser.choice(
                    "`default`, `private` or `shared`",
                    &[
                        (Keyword::Default, OriginalSharing::Default),
                        (Keyword::Private, OriginalSharing::Private),
                        (Keyword::Shared, OriginalSharing::Shared),
                    ],
                )
            })?;
            return Ok(Some(ReductionModifier::Original(sharing)));
        }
        let modifier = match self.kind().keyword() {
            Some(Keyword::Task) => ReductionModifier::Task,
            Some(Keyword::Inscan) => ReductionModifier::Inscan,
            Some(Keyword::Default) => ReductionModifier::Default,
            _ => return Ok(None),
        };
        if *self.next_kind() != TokenKind::Comma {
            return Ok(None);
        }
        self.advance();
        Ok(Some(modifier))
    }

    /// `[strict | relaxed,] step(…), identifier : list`
    pub(super) fn induction(&mut self) -> Result<OmpClausePayload, ParseError> {
        let missing = self.invalid_clause(ClauseError::NoStep);
        let mut modifier = None;
        let mut step = None;
        loop {
            let is_modifier = *self.next_kind() == TokenKind::Comma;
            match self.kind().keyword() {
                Some(Keyword::Step) if self.at_call_of(Keyword::Step) => {
                    self.set(&mut step, |parser| {
                        parser.advance();
                        parser.parenthesized(Self::value)
                    })?;
                }
                Some(Keyword::Strict) if is_modifier => self.set(&mut modifier, |parser| {
                    parser.advance();
                    Ok(OmpInductionModifier::Strict)
                })?,
                Some(Keyword::Relaxed) if is_modifier => self.set(&mut modifier, |parser| {
                    parser.advance();
                    Ok(OmpInductionModifier::Relaxed)
                })?,
                _ => break,
            }
            self.expect(&TokenKind::Comma)?;
        }
        let identifier = self.induction_identifier()?;
        self.expect(&TokenKind::Colon)?;
        Ok(OmpClausePayload::Induction {
            modifier,
            step: step.ok_or(missing)?,
            identifier,
            items: self.variables()?,
        })
    }
}
