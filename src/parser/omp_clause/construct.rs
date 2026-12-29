//! Names of directives in the arguments of clauses.

use std::ops::Range;

use super::{ParseError, Parser};
use crate::ast::{OmpClauseKind, OmpDirectiveKind};
use crate::host::{HostLanguage, Token, TokenKind};
use crate::openmp_rules;

/// The construct that a modifier of a clause names, and the tokens of this
/// modifier with one of the separators at its sides.
///
/// Every clause can name the construct that it applies to, in front of its
/// arguments as in `if(parallel: c)` or behind them as in `linear(x: simd)`.
pub(super) fn named_construct(
    tokens: &[Token],
    kind: OmpClauseKind,
    directive: OmpDirectiveKind,
    language: HostLanguage,
) -> Option<(OmpDirectiveKind, Range<usize>)> {
    let separators = separators(tokens, language);
    let is_colon = |&index: &usize| tokens[index].kind == TokenKind::Colon;
    let colon = separators.iter().position(is_colon)?;
    let is_behind = kind.has_modifiers_behind_arguments();
    let modifiers = if is_behind {
        &separators[colon..]
    } else {
        &separators[..=colon]
    };
    let last = modifiers[modifiers.len() - 1];
    modifiers.windows(2).find_map(|ends| {
        let (start, end) = (ends[0], ends[1]);
        let name = tokens[start + 1..end].iter().map(|token| &token.kind);
        let construct = directive_of(name, language)?;
        let is_modifier_of_the_clause = matches!(
            (kind, construct),
            (OmpClauseKind::Schedule, OmpDirectiveKind::Simd)
                | (OmpClauseKind::Apply, OmpDirectiveKind::Split)
        );
        if is_modifier_of_the_clause || !openmp_rules::is_constituent(directive, construct) {
            return None;
        }
        let is_last = end == last;
        // Operations of the program can have the name of a construct.
        if is_last && kind.has_operation() {
            return None;
        }
        if is_behind {
            return Some((
                construct,
                if is_last {
                    start..end
                } else {
                    start + 1..end + 1
                },
            ));
        }
        let is_only = is_last && start == modifiers[0];
        // A clause has one list of modifiers with one colon.
        if is_only && separators[colon + 1..].iter().any(is_colon) {
            return None;
        }
        Some((
            construct,
            if is_last && !is_only {
                start..end
            } else {
                start + 1..end + 1
            },
        ))
    })
}

/// The parentheses of a clause and, between them, the commas and colons that
/// belong to nothing else
fn separators(tokens: &[Token], language: HostLanguage) -> Vec<usize> {
    let mut found = Vec::new();
    let mut template_arguments = 0..0;
    let mut depth = 0_usize;
    let mut conditions = 0_usize;
    for (index, token) in tokens.iter().enumerate() {
        if template_arguments.contains(&index) {
            continue;
        }
        match token.kind {
            TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace => {
                if depth == 0 {
                    found.push(index);
                }
                depth += 1;
            }
            TokenKind::Less if language == HostLanguage::Cpp => {
                let start = index + 1;
                if let Some(length) = length_of_template_arguments(&tokens[start..]) {
                    template_arguments = start..start + length;
                }
            }
            TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    found.push(index);
                }
            }
            TokenKind::Question if depth == 1 => conditions += 1,
            TokenKind::Colon if depth == 1 && conditions > 0 => conditions -= 1,
            TokenKind::Colon | TokenKind::Comma if depth == 1 => found.push(index),
            _ => {}
        }
    }
    found
}

/// How many tokens stand between a `<` and the `>` that ends a list of template
/// arguments. A `<` without such an end is a comparison: the colon of a clause
/// is outside of its expressions.
fn length_of_template_arguments(tokens: &[Token]) -> Option<usize> {
    let mut lists = 1_usize;
    let mut depth = 0_usize;
    let mut conditions = 0_usize;
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace => depth += 1,
            TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => {
                depth = depth.checked_sub(1)?;
            }
            _ if depth > 0 => {}
            TokenKind::Less => lists += 1,
            TokenKind::Greater if lists == 1 => return Some(index),
            TokenKind::ShiftRight if lists <= 2 => return Some(index),
            TokenKind::Greater => lists -= 1,
            TokenKind::ShiftRight => lists -= 2,
            TokenKind::Question => conditions += 1,
            TokenKind::Colon => conditions = conditions.checked_sub(1)?,
            _ => {}
        }
    }
    None
}

/// The directive with this name
fn directive_of<'t>(
    name: impl Iterator<Item = &'t TokenKind>,
    language: HostLanguage,
) -> Option<OmpDirectiveKind> {
    let is_fortran = language == HostLanguage::Fortran;
    let mut words = Vec::new();
    let mut can_separate = false;
    for token in name {
        match token {
            TokenKind::Word(word) => match word.keyword() {
                Some(keyword) => match keyword.joined_words() {
                    Some(joined) => words.extend(joined),
                    None => words.push(keyword),
                },
                None if is_fortran => {
                    words.extend(OmpDirectiveKind::split_name(word.identifier().as_str())?)
                }
                None => return None,
            },
            TokenKind::Plus if is_fortran && can_separate => {
                can_separate = false;
                continue;
            }
            _ => return None,
        }
        can_separate = true;
    }
    if can_separate {
        OmpDirectiveKind::from_words(&words)
    } else {
        None
    }
}

impl Parser<'_> {
    pub(super) fn directive_name(&mut self) -> Result<OmpDirectiveKind, ParseError> {
        let error = self.unexpected("name of a directive");
        let count = self
            .kinds()
            .take_while(|kind| matches!(kind, TokenKind::Word(_) | TokenKind::Plus))
            .count();
        let directive = directive_of(self.kinds().take(count), self.language()).ok_or(error)?;
        for _ in 0..count {
            self.advance();
        }
        Ok(directive)
    }
}
