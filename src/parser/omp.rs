//! Whole OpenMP directives.

use super::shared::{Commas, broken_rule};
use super::{DirectiveError, Part};
use crate::ast::{OmpDirective, OmpDirectiveKind, OmpDirectiveSourceAlias};
use crate::host::parser::Parser;
use crate::host::{HostLanguage, ParseError, TokenKind, Word};
use crate::keyword::{Keyword, Words};

/// The words of a name that one token spells
pub(super) struct NameWords {
    pub(super) words: Vec<Keyword>,
    /// How the token joins them, if there are several
    alias: Option<OmpDirectiveSourceAlias>,
}

impl NameWords {
    /// Finds the words of a directive's name in `declare_target`, and in
    /// Fortran in `paralleldo`, too.
    pub(super) fn of(word: &Word, language: HostLanguage) -> Option<Self> {
        if let Some(keyword) = word.keyword() {
            return Some(match keyword.joined_words() {
                Some(words) => Self {
                    words: words.to_vec(),
                    alias: Some(OmpDirectiveSourceAlias::OpenMp60Underscore),
                },
                None => Self {
                    words: vec![keyword],
                    alias: None,
                },
            });
        }
        if language != HostLanguage::Fortran {
            return None;
        }
        Some(Self {
            words: OmpDirectiveKind::split_name(word.identifier().as_str())?,
            alias: Some(OmpDirectiveSourceAlias::FortranCompact),
        })
    }
}

impl Parser<'_> {
    /// `name [(arguments)] [clause [[,] clause] …]`
    pub(super) fn omp_directive(&mut self, commas: Commas) -> Result<OmpDirective, DirectiveError> {
        let start = self.span();
        let (kind, alias) = self
            .omp_directive_name()
            .map_err(|error| DirectiveError::new(Part::Name, error))?;
        let span = self.through(start);
        let (parameter, clauses) = if kind == OmpDirectiveKind::DeclareReduction {
            let reduction = self
                .declare_reduction(commas)
                .map_err(|error| DirectiveError::new(Part::Arguments, error))?;
            (Some(reduction), Vec::new())
        } else {
            let parameter = self
                .omp_directive_arguments(kind)
                .map_err(|error| DirectiveError::new(Part::Arguments, error))?;
            let clauses = self
                .clauses(commas, |parser, separator| {
                    parser.omp_clause(kind, separator)
                })
                .map_err(|error| DirectiveError::new(Part::Clauses, error))?;
            let parameter = if kind == OmpDirectiveKind::Flush && parameter.is_none() {
                self.omp_directive_arguments(kind)
                    .map_err(|error| DirectiveError::new(Part::Arguments, error))?
            } else {
                parameter
            };
            (parameter, clauses)
        };
        OmpDirective::new(kind, parameter, clauses, alias, span)
            .map_err(|error| DirectiveError::new(Part::Arguments, broken_rule(span, error)))
    }

    /// The longest name of a directive that the next words form
    pub(super) fn omp_directive_name(
        &mut self,
    ) -> Result<(OmpDirectiveKind, Option<OmpDirectiveSourceAlias>), ParseError> {
        let error = self.unexpected("name of a directive");
        let mut words = Vec::new();
        let mut alias = None;
        let mut found = None;
        for (index, kind) in self.kinds().enumerate() {
            let TokenKind::Word(word) = kind else {
                break;
            };
            let Some(name) = NameWords::of(word, self.language()) else {
                break;
            };
            words.extend(name.words);
            alias = alias.or(name.alias);
            if words.len() > Words::MAX {
                break;
            }
            if let Some(kind) = OmpDirectiveKind::from_words(&words) {
                found = Some((index + 1, kind, alias));
            }
        }
        let (count, kind, alias) = found.ok_or(error)?;
        self.skip(count);
        Ok((kind, alias))
    }

    /// A directive inside a clause
    pub(super) fn nested_directive(&mut self, commas: Commas) -> Result<OmpDirective, ParseError> {
        self.nested_structure(|parser| Ok(parser.omp_directive(commas)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::parser::parse_all;
    use crate::version::HostLanguageProfile;

    fn name(
        source: &str,
        language: HostLanguage,
    ) -> Result<(OmpDirectiveKind, Option<OmpDirectiveSourceAlias>), ParseError> {
        let profile = HostLanguageProfile::latest(language);
        parse_all(source, profile, |parser| parser.omp_directive_name())
    }

    #[test]
    fn every_name_is_found_as_a_whole() {
        for kind in OmpDirectiveKind::ALL.iter().copied() {
            for language in [HostLanguage::C, HostLanguage::Cpp, HostLanguage::Fortran] {
                assert_eq!(name(kind.as_str(), language), Ok((kind, None)));
            }
        }
    }

    #[test]
    fn fortran_does_not_need_blanks_between_the_words() {
        for kind in OmpDirectiveKind::ALL.iter().copied() {
            let joined = kind.as_str().replace(' ', "");
            let (found, _) = name(&joined, HostLanguage::Fortran).expect("name without blanks");
            assert_eq!(found, kind);
            if joined != kind.as_str() {
                assert!(name(&joined, HostLanguage::C).is_err(), "{joined}");
            }
        }
    }

    #[test]
    fn openmp_6_joins_words_with_underscores() {
        use OmpDirectiveKind as Kind;

        for (spelling, kind) in [
            ("cancellation_point", Kind::CancellationPoint),
            ("declare_induction", Kind::DeclareInduction),
            ("declare_mapper", Kind::DeclareMapper),
            ("declare_reduction", Kind::DeclareReduction),
            ("declare_simd", Kind::DeclareSimd),
            ("declare_target", Kind::DeclareTarget),
            ("declare_variant", Kind::DeclareVariant),
            ("begin declare_target", Kind::BeginDeclareTarget),
            ("end declare_target", Kind::EndDeclareTarget),
            ("begin declare_variant", Kind::BeginDeclareVariant),
            ("end declare_variant", Kind::EndDeclareVariant),
            ("task_iteration", Kind::TaskIteration),
            ("target_enter_data", Kind::TargetEnterData),
            ("target_exit_data", Kind::TargetExitData),
            ("target_data", Kind::TargetData),
            ("end target_data", Kind::EndTargetData),
            ("target_update", Kind::TargetUpdate),
        ] {
            let alias = OmpDirectiveSourceAlias::OpenMp60Underscore;
            assert_eq!(name(spelling, HostLanguage::C), Ok((kind, Some(alias))));
        }
    }
}
