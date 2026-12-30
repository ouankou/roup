//! Whole OpenACC directives.

use super::shared::{Commas, broken_rule};
use super::{DirectiveError, Part};
use crate::ast::{
    AccCacheDirective, AccCacheItem, AccDirective, AccDirectiveKind, AccDirectiveParameter,
    AccEndKind, AccRoutineDirective, AccWaitDirective,
};
use crate::host::parser::Parser;
use crate::host::{ParseError, TokenKind};
use crate::keyword::Keyword;

impl Parser<'_> {
    /// `name [(arguments)] [clause [[,] clause] …]`
    pub(super) fn acc_directive(&mut self) -> Result<AccDirective, DirectiveError> {
        let start = self.span();
        let kind = self
            .acc_name("name of a directive", AccDirectiveKind::from_words)
            .map_err(|error| DirectiveError::new(Part::Name, error))?;
        let span = self.through(start);
        let parameter = self
            .acc_directive_arguments(kind)
            .map_err(|error| DirectiveError::new(Part::Arguments, error))?;
        let clauses = self
            .clauses(Commas::Clauses, |parser, _| parser.acc_clause(kind))
            .map_err(|error| DirectiveError::new(Part::Clauses, error))?;
        AccDirective::new(kind, parameter, clauses, span)
            .map_err(|error| DirectiveError::new(Part::Arguments, broken_rule(span, error)))
    }

    /// The longest name that the next words form.  None has more than two.
    fn acc_name<K>(
        &mut self,
        expected: &'static str,
        from_words: impl Fn(&[Keyword]) -> Option<K>,
    ) -> Result<K, ParseError> {
        let words: Vec<_> = [self.kind(), self.next_kind()]
            .into_iter()
            .map_while(TokenKind::keyword)
            .collect();
        for count in (1..=words.len()).rev() {
            if let Some(kind) = from_words(&words[..count]) {
                self.skip(count);
                return Ok(kind);
            }
        }
        Err(self.unexpected(expected))
    }

    fn acc_directive_arguments(
        &mut self,
        kind: AccDirectiveKind,
    ) -> Result<Option<AccDirectiveParameter>, ParseError> {
        use AccDirectiveKind as Kind;
        use AccDirectiveParameter as Argument;

        let has_parentheses = self.at(&TokenKind::LeftParen);
        Ok(Some(match kind {
            Kind::Cache => Argument::Cache(self.parenthesized(Self::cached)?),
            Kind::Wait if has_parentheses => {
                let (devnum, queues, has_keyword) = self.parenthesized(Self::queues)?;
                Argument::Wait(Box::new(AccWaitDirective::new(devnum, queues, has_keyword)))
            }
            Kind::Routine if has_parentheses => {
                Argument::Routine(AccRoutineDirective::new(self.parenthesized(Self::name)?))
            }
            Kind::End => Argument::End(
                self.acc_name("name of a directive with an end", AccEndKind::from_words)?,
            ),
            _ => return Ok(None),
        }))
    }

    /// `[readonly :] items`
    fn cached(&mut self) -> Result<AccCacheDirective, ParseError> {
        let is_readonly = self
            .modifier("`readonly`", &[(Keyword::Readonly, ())])?
            .is_some();
        let items = self.list(|parser| {
            let start = parser.span();
            let variable = parser.variable()?;
            AccCacheItem::new(variable).map_err(|error| broken_rule(parser.through(start), error))
        })?;
        Ok(AccCacheDirective::new(is_readonly, items))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{AccClausePayload, AccDeviceType};
    use crate::host::NameRoot;
    use crate::parser::parse_openacc;
    use crate::version::{HostLanguage, HostLanguageProfile, SourceForm};

    fn pragma(directive: &str) -> AccDirective {
        pragma_in(HostLanguage::C, directive)
    }

    fn pragma_in(language: HostLanguage, directive: &str) -> AccDirective {
        let source = format!("#pragma acc {directive}");
        let host = HostLanguageProfile::latest(language);
        match parse_openacc(&source, SourceForm::Pragma, host) {
            Ok(directive) => directive,
            Err(error) => panic!("{directive}: {error:?}"),
        }
    }

    #[test]
    fn the_longest_name_wins() {
        for kind in AccDirectiveKind::ALL {
            let source = match kind {
                AccDirectiveKind::Cache => "cache(a[0])".to_owned(),
                AccDirectiveKind::End => "end parallel loop".to_owned(),
                kind => kind.as_str().to_owned(),
            };
            assert_eq!(pragma(&source).kind(), *kind);
        }
        let end = pragma("end parallel loop");
        assert_eq!(
            end.parameter(),
            Some(&AccDirectiveParameter::End(AccEndKind::ParallelLoop))
        );
    }

    #[test]
    fn cache_and_wait_have_modifiers() {
        let cache = pragma("cache( readonly : values[0:n], tile[index] )");
        let Some(AccDirectiveParameter::Cache(cache)) = cache.parameter() else {
            panic!("{cache:?}")
        };
        assert!(cache.readonly());
        assert_eq!(cache.items().len(), 2);

        let wait = pragma("wait( devnum : a ? b : c : queues : first, second ) async");
        assert_eq!(wait.clauses().len(), 1);
        let Some(AccDirectiveParameter::Wait(wait)) = wait.parameter() else {
            panic!("{wait:?}")
        };
        assert_eq!(wait.devnum().unwrap().to_string(), "a ? b : c");
        assert!(wait.has_queues_keyword());
        assert_eq!(wait.queues().len(), 2);
    }

    #[test]
    fn a_routine_can_be_in_a_namespace_or_class() {
        let routine = pragma_in(
            HostLanguage::Cpp,
            "routine(::library::Table<int>::find) seq",
        );
        let Some(AccDirectiveParameter::Routine(function)) = routine.parameter() else {
            panic!("{routine:?}")
        };
        assert_eq!(function.name().root, NameRoot::Global);
        let segments: Vec<_> = function
            .name()
            .segments
            .iter()
            .map(|segment| segment.identifier.as_str())
            .collect();
        assert_eq!(segments, ["library", "Table", "find"]);
    }

    #[test]
    fn a_device_type_can_have_any_name() {
        let parallel = pragma("parallel device_type(nvidia, HOST)");
        let AccClausePayload::DeviceType(types) = parallel.clauses()[0].payload() else {
            panic!("{parallel:?}")
        };
        assert!(matches!(
            types.as_slice(),
            [AccDeviceType::Named(name), AccDeviceType::Host] if name.as_str() == "nvidia"
        ));
    }
}
