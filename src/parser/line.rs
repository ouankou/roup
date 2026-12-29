//! The line of a directive.
//!
//! A directive can continue on further lines of the source.  This module joins
//! them, and it finds the sentinel of a directive in Fortran, which is a
//! comment for the host language.

use std::borrow::Cow;

use super::Dialect;
use crate::host::{Lexer, ParseError, ParseErrorKind};
use crate::source::{Locator, Piece};
use crate::version::{HostLanguageProfile, SourceForm};

/// A directive on a single line.
#[derive(Debug)]
pub(super) struct DirectiveLine<'s> {
    source: &'s str,
    /// The source without the marks of continued lines.  The sentinel is
    /// missing in Fortran.
    text: Cow<'s, str>,
    /// Where the parts of the text stand in the source
    pieces: Vec<Piece>,
}

impl<'s> DirectiveLine<'s> {
    pub(super) fn new(
        source: &'s str,
        form: SourceForm,
        dialect: Dialect,
    ) -> Result<Self, ParseError> {
        let pieces = match form {
            SourceForm::Pragma => lines_of_pragma(source)?,
            SourceForm::FortranFree | SourceForm::FortranFixed => {
                lines_of_fortran(source, form, dialect)?
            }
        };
        let text = match pieces.as_slice() {
            [(start, content)] if *start == 0 => Cow::Borrowed(*content),
            _ => pieces.iter().map(|(_, content)| *content).collect(),
        };
        let mut length = 0;
        let pieces = pieces
            .into_iter()
            .map(|(start, content)| {
                let piece = Piece {
                    text: length,
                    source: start,
                };
                length += content.len();
                piece
            })
            .collect();
        Ok(Self {
            source,
            text,
            pieces,
        })
    }

    pub(super) fn lexer(&self, profile: HostLanguageProfile) -> Lexer<'_> {
        Lexer::of_pieces(&self.text, self.source, &self.pieces, profile)
    }
}

/// Parts of the source, each with its position
type Lines<'s> = Vec<(usize, &'s str)>;

fn lines_of_pragma(source: &str) -> Result<Lines<'_>, ParseError> {
    let mut lines = Vec::new();
    let mut start = 0;
    loop {
        let (content, next) = line(source, start)?;
        match next {
            Some(next) if !is_blank(&source[next..]) => {
                let Some(content) = content.strip_suffix('\\') else {
                    return Err(error(source, next, ParseErrorKind::LineNotContinued));
                };
                lines.push((start, content));
                start = next;
            }
            _ => {
                let content = match next {
                    Some(_) => content.strip_suffix('\\').unwrap_or(content),
                    None => content,
                };
                lines.push((start, content));
                return Ok(lines);
            }
        }
    }
}

fn lines_of_fortran(
    source: &str,
    form: SourceForm,
    dialect: Dialect,
) -> Result<Lines<'_>, ParseError> {
    let mut lines = Vec::new();
    let mut start = behind_blanks(source, 0);
    start += sentinel(&source[start..], form, dialect)
        .ok_or_else(|| error(source, start, ParseErrorKind::NoSentinel))?;
    let mut quote = None;
    loop {
        let (content, next) = line(source, start)?;
        let code = without_comment(content, &mut quote);
        let continued = code.trim_end().strip_suffix('&');
        match (continued, next) {
            (Some(code), Some(next)) if !is_blank(&source[next..]) => {
                lines.push((start, code));
                start = start_of_continuation(source, next, form, dialect)?;
            }
            (None, Some(next)) if !is_blank(&source[next..]) => {
                return Err(error(source, next, ParseErrorKind::LineNotContinued));
            }
            _ => {
                lines.push((start, content));
                return Ok(lines);
            }
        }
    }
}

/// The content of a line and the start of the next one
fn line(source: &str, start: usize) -> Result<(&str, Option<usize>), ParseError> {
    let rest = &source[start..];
    let Some(length) = rest.find(['\n', '\r']) else {
        return Ok((rest, None));
    };
    let content = &rest[..length];
    let newline = if rest[length..].starts_with("\r\n") {
        2
    } else if rest[length..].starts_with('\n') {
        1
    } else {
        return Err(error(
            source,
            start + length,
            ParseErrorKind::LineNotContinued,
        ));
    };
    Ok((content, Some(start + length + newline)))
}

/// Where the directive goes on, on a line that continues it: behind a second
/// `&`, behind the sentinel, or at the start of the line
fn start_of_continuation(
    source: &str,
    line: usize,
    form: SourceForm,
    dialect: Dialect,
) -> Result<usize, ParseError> {
    let first = behind_blanks(source, line);
    let rest = &source[first..];
    let Some(length) = sentinel(rest, form, dialect) else {
        let has_other_sentinel = Dialect::ALL
            .iter()
            .any(|other| sentinel(rest, form, *other).is_some());
        return if has_other_sentinel || rest.starts_with('!') {
            Err(error(source, first, ParseErrorKind::NoSentinel))
        } else if rest.starts_with('&') {
            Ok(first + 1)
        } else {
            Ok(line)
        };
    };
    let start = first + length;
    let mark = behind_blanks(source, start);
    Ok(if source[mark..].starts_with('&') {
        mark + 1
    } else {
        start
    })
}

/// The length of the sentinel at the start of the text.  Conditional
/// compilation has the short form of it.
fn sentinel(text: &str, form: SourceForm, dialect: Dialect) -> Option<usize> {
    const SHORT: usize = "!$".len();

    let (start, rest) = text.split_at_checked(SHORT)?;
    match start {
        "!$" => {}
        "c$" | "C$" | "*$" if form == SourceForm::FortranFixed => {}
        _ => return None,
    }
    let name = dialect.keyword().as_str();
    let has_name = rest
        .get(..name.len())
        .is_some_and(|word| word.eq_ignore_ascii_case(name));
    let length = SHORT + if has_name { name.len() } else { 0 };
    text[length..]
        .chars()
        .next()
        .is_none_or(|next| matches!(next, ' ' | '\t' | '&' | '\r' | '\n'))
        .then_some(length)
}

/// The part in front of a comment.  A string can continue on the next line.
fn without_comment<'s>(content: &'s str, quote: &mut Option<char>) -> &'s str {
    for (index, character) in content.char_indices() {
        match (*quote, character) {
            // Two of them are one inside a string, which this ends and starts
            // again.
            (Some(delimiter), _) if character == delimiter => *quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => *quote = Some(character),
            (None, '!') => return &content[..index],
            (None, _) => {}
        }
    }
    content
}

fn behind_blanks(source: &str, start: usize) -> usize {
    source.len() - source[start..].trim_start_matches([' ', '\t']).len()
}

fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

fn error(source: &str, start: usize, kind: ParseErrorKind) -> ParseError {
    let end = source.ceil_char_boundary(start + 1);
    ParseError {
        span: Locator::new(source).span(start..end),
        kind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{HostLanguage, TokenKind};
    use SourceForm::{FortranFixed, FortranFree, Pragma};

    /// What the tokens cover in the source
    fn tokens(source: &str, form: SourceForm) -> Vec<&str> {
        let line = DirectiveLine::new(source, form, Dialect::OpenMp).expect("valid lines");
        let language = match form {
            Pragma => HostLanguage::C,
            FortranFree | FortranFixed => HostLanguage::Fortran,
        };
        let lexer = line.lexer(HostLanguageProfile::latest(language));
        lexer
            .tokenize()
            .expect("valid tokens")
            .iter()
            .filter(|token| token.kind != TokenKind::End)
            .map(|token| token.span.slice(source).expect("span in the source"))
            .collect()
    }

    fn failure(source: &str, form: SourceForm) -> (ParseErrorKind, usize) {
        let error = DirectiveLine::new(source, form, Dialect::OpenMp).expect_err("invalid lines");
        (error.kind, error.span.start_byte())
    }

    #[test]
    fn a_backslash_joins_lines_even_inside_a_token() {
        assert_eq!(
            tokens(
                "#pragma omp paral\\\nlel private(α) \\\r\n  if(b)\n",
                Pragma
            ),
            [
                "#",
                "pragma",
                "omp",
                "paral\\\nlel",
                "private",
                "(",
                "α",
                ")",
                "if",
                "(",
                "b",
                ")"
            ],
        );
        assert_eq!(
            tokens("#pragma omp /* a \\\n b */ for // c \\\n d", Pragma),
            ["#", "pragma", "omp", "for"],
        );
        assert_eq!(tokens("#pragma omp for \\\n", Pragma).len(), 4);
    }

    #[test]
    fn a_pragma_ends_with_its_line() {
        use ParseErrorKind::LineNotContinued;

        for (source, place) in [
            ("#pragma omp parallel\nprivate(x)", 21),
            ("#pragma omp parallel\\  \nfor", 24),
            ("#pragma omp parallel \\\rfor", 22),
        ] {
            assert_eq!(failure(source, Pragma), (LineNotContinued, place));
        }
    }

    #[test]
    fn an_ampersand_joins_lines_in_fortran() {
        for (source, expected) in [
            ("!$omp parallel&\n!$omp& do", &["parallel", "do"][..]),
            ("!$omp parallel &\n!$omp do", &["parallel", "do"]),
            ("!$omp parallel & ! a & b\n do", &["parallel", "do"]),
            ("!$OMP parallel &\n & do ! c", &["parallel", "do"]),
            ("!$omp parallel&\n!$omp&do", &["parallel&\n!$omp&do"]),
            (
                "!$omp a('!&', &\n!$omp& b)",
                &["a", "(", "'!&'", ",", "b", ")"],
            ),
        ] {
            assert_eq!(tokens(source, FortranFree), expected, "{source}");
        }
    }

    #[test]
    fn the_sentinel_depends_on_the_source_form() {
        for source in ["!$omp do", "  !$OMP do", "C$omp do", "c$OMP do", "*$omp do"] {
            assert_eq!(tokens(source, FortranFixed), ["do"], "{source}");
        }
        for source in ["C$omp do", "!$ompx do", "!$acc loop", "do", ""] {
            assert_eq!(
                failure(source, FortranFree),
                (ParseErrorKind::NoSentinel, 0)
            );
        }
    }

    #[test]
    fn a_line_must_continue_the_same_directive() {
        use ParseErrorKind::{LineNotContinued, NoSentinel};

        for (source, expected) in [
            ("!$omp do\n!$omp private(x)", (LineNotContinued, 9)),
            ("!$omp do &\n!$acc& private(x)", (NoSentinel, 11)),
            ("!$omp do &\n! private(x)", (NoSentinel, 11)),
        ] {
            assert_eq!(failure(source, FortranFree), expected);
        }
    }
}
