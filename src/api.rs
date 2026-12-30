//! Strict, version-aware public parsing facade.
//!
//! The facade performs no clause normalization or repair pass.  It checks after
//! the parser which versions have the directive and its parts.
//! Syntax availability is cumulative: both `VersionPolicy::Any` and exact
//! modes accept standardized historical forms even when a later specification
//! removed them. Exact modes reject only syntax introduced after the selected
//! version.
//!
//! Compatibility is intersected across the directive spelling and every typed
//! clause, modifier, argument form, historical alias, and nested directive.
//! Errors of the parser point at the token that does not fit.  Broken rules of
//! the specification point at the name of the clause that breaks them, or cover
//! the complete input.

use crate::ast::{AccDirective, OmpDirective};
use crate::availability::{
    openacc_compatible_versions, openacc_directive_availability, openmp_compatible_versions,
    openmp_directive_availability,
};
use crate::c_layout::CLayout;
use crate::diagnostic::{Diagnostic, DiagnosticCode};
use crate::feature_availability::{
    FeatureAvailability, openacc_clause_syntax_availability,
    openacc_directive_parameter_availability, openmp_clause_syntax_availability,
    openmp_directive_spelling_availability,
};
use crate::host::{LexErrorKind, ParseErrorKind};
use crate::parser::{self, DirectiveError, Part};
use crate::source::Span;
use crate::validation::{
    SemanticFactProvider, SemanticFacts, validate_openacc, validate_openacc_with_facts,
    validate_openmp, validate_openmp_with_facts,
};
use crate::version::{
    DirectiveVersion, HostLanguageProfile, OpenAccVersion, OpenMpVersion, SourceForm,
    VersionPolicy, VersionSet,
};

/// Strict OpenMP parser configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OpenMpConfig {
    version_policy: VersionPolicy<OpenMpVersion>,
    host: HostLanguageProfile,
    source_form: SourceForm,
}

impl OpenMpConfig {
    /// Creates a configuration using union-version parsing.
    pub fn new(host: HostLanguageProfile, source_form: SourceForm) -> Result<Self, Diagnostic> {
        validate_host_source_form(host, source_form)?;
        Ok(Self {
            version_policy: VersionPolicy::Any,
            host,
            source_form,
        })
    }

    /// Creates a configuration restricted to one OpenMP version.
    pub fn exact(
        version: OpenMpVersion,
        host: HostLanguageProfile,
        source_form: SourceForm,
    ) -> Result<Self, Diagnostic> {
        Self::new(host, source_form)
            .map(|config| config.with_version_policy(VersionPolicy::Exact(version)))
    }

    /// Replaces the version policy while retaining the validated host profile.
    #[must_use]
    pub const fn with_version_policy(
        mut self,
        version_policy: VersionPolicy<OpenMpVersion>,
    ) -> Self {
        self.version_policy = version_policy;
        self
    }

    #[must_use]
    pub const fn version_policy(self) -> VersionPolicy<OpenMpVersion> {
        self.version_policy
    }

    #[must_use]
    pub const fn host(self) -> HostLanguageProfile {
        self.host
    }

    #[must_use]
    pub const fn source_form(self) -> SourceForm {
        self.source_form
    }

    #[must_use]
    pub const fn parser(self) -> OpenMpParser {
        OpenMpParser { config: self }
    }
}

/// Strict OpenACC parser configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OpenAccConfig {
    version_policy: VersionPolicy<OpenAccVersion>,
    host: HostLanguageProfile,
    source_form: SourceForm,
}

impl OpenAccConfig {
    /// Creates a configuration using union-version parsing.
    pub fn new(host: HostLanguageProfile, source_form: SourceForm) -> Result<Self, Diagnostic> {
        validate_host_source_form(host, source_form)?;
        Ok(Self {
            version_policy: VersionPolicy::Any,
            host,
            source_form,
        })
    }

    /// Creates a configuration restricted to one OpenACC version.
    pub fn exact(
        version: OpenAccVersion,
        host: HostLanguageProfile,
        source_form: SourceForm,
    ) -> Result<Self, Diagnostic> {
        Self::new(host, source_form)
            .map(|config| config.with_version_policy(VersionPolicy::Exact(version)))
    }

    /// Replaces the version policy while retaining the validated host profile.
    #[must_use]
    pub const fn with_version_policy(
        mut self,
        version_policy: VersionPolicy<OpenAccVersion>,
    ) -> Self {
        self.version_policy = version_policy;
        self
    }

    #[must_use]
    pub const fn version_policy(self) -> VersionPolicy<OpenAccVersion> {
        self.version_policy
    }

    #[must_use]
    pub const fn host(self) -> HostLanguageProfile {
        self.host
    }

    #[must_use]
    pub const fn source_form(self) -> SourceForm {
        self.source_form
    }

    #[must_use]
    pub const fn parser(self) -> OpenAccParser {
        OpenAccParser { config: self }
    }
}

/// A configured strict OpenMP parser.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OpenMpParser {
    config: OpenMpConfig,
}

impl OpenMpParser {
    #[must_use]
    pub const fn new(config: OpenMpConfig) -> Self {
        Self { config }
    }

    #[must_use]
    pub const fn config(self) -> OpenMpConfig {
        self.config
    }

    /// Parse and apply every context-independent structural and clause rule.
    ///
    /// This method deliberately does not claim to validate facts that require
    /// an embedding compiler, such as declaration placement or host-language
    /// constant-expression classification. Use [`Self::parse_with_facts`] when
    /// those semantic checks are required.
    pub fn parse(&self, source: &str) -> Result<ParsedOpenMpDirective, Diagnostic> {
        self.parse_leniently(source)?.strictly()
    }

    /// Parse a directive that may break rules of the specification.
    ///
    /// A text that is no directive is an error, and so is an argument that means
    /// nothing, such as `collapse(0)`.
    /// [`ParsedOpenMpDirective::violation`] tells which rule the directive breaks.
    pub fn parse_leniently(&self, source: &str) -> Result<ParsedOpenMpDirective, Diagnostic> {
        self.parse_impl(source, None::<&SemanticFacts>)
    }

    /// Parse and validate with semantic facts supplied by the embedding compiler.
    /// Every required fact must be present; missing facts are hard errors.
    pub fn parse_with_facts(
        &self,
        source: &str,
        facts: &SemanticFacts,
    ) -> Result<ParsedOpenMpDirective, Diagnostic> {
        self.parse_impl(source, Some(facts))?.strictly()
    }

    /// Parse and validate using compiler-owned on-demand semantic queries.
    pub fn parse_with_provider(
        &self,
        source: &str,
        facts: &impl SemanticFactProvider,
    ) -> Result<ParsedOpenMpDirective, Diagnostic> {
        self.parse_impl(source, Some(facts))?.strictly()
    }

    fn parse_impl(
        &self,
        source: &str,
        facts: Option<&impl SemanticFactProvider>,
    ) -> Result<ParsedOpenMpDirective, Diagnostic> {
        let openmp = parser::parse_openmp(source, self.config.source_form, self.config.host)
            .map_err(directive_error)?;
        let kind = openmp.kind();
        let language = self.config.host.language();
        let mut versions = CompatibleVersions {
            directive: kind.as_str(),
            versions: openmp_compatible_versions(openmp_directive_availability(kind), language),
            source: Span::entire(source),
            nonstandard: None,
        };
        versions.permit_directive(openmp_directive_spelling_availability(&openmp, language));
        for clause in openmp.clauses() {
            versions.permit_clause(
                clause.kind().as_str(),
                clause.span(),
                openmp_clause_syntax_availability(kind, clause, language),
            );
        }
        let (compatible_versions, unavailable) = versions.enforce(self.config.version_policy);
        let policy = self.config.version_policy;
        let span = Span::entire(source);
        let validity = match facts {
            Some(facts) => validate_openmp_with_facts(&openmp, policy, span, facts),
            None => validate_openmp(&openmp, policy, span),
        };

        Ok(ParsedOpenMpDirective {
            directive: openmp,
            compatible_versions,
            violation: unavailable.or(validity.err()),
        })
    }
}

/// A configured strict OpenACC parser.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OpenAccParser {
    config: OpenAccConfig,
}

impl OpenAccParser {
    #[must_use]
    pub const fn new(config: OpenAccConfig) -> Self {
        Self { config }
    }

    #[must_use]
    pub const fn config(self) -> OpenAccConfig {
        self.config
    }

    /// Parse and apply every context-independent structural and clause rule.
    pub fn parse(&self, source: &str) -> Result<ParsedOpenAccDirective, Diagnostic> {
        self.parse_leniently(source)?.strictly()
    }

    /// Parse a directive that may break rules of the specification.
    ///
    /// A text that is no directive is an error, and so is an argument that means
    /// nothing, such as `collapse(0)`.
    /// [`ParsedOpenAccDirective::violation`] tells which rule the directive breaks.
    pub fn parse_leniently(&self, source: &str) -> Result<ParsedOpenAccDirective, Diagnostic> {
        self.parse_impl(source, None::<&SemanticFacts>)
    }

    /// Parse and validate with semantic facts supplied by the embedding compiler.
    /// Every required fact must be present; missing facts are hard errors.
    pub fn parse_with_facts(
        &self,
        source: &str,
        facts: &SemanticFacts,
    ) -> Result<ParsedOpenAccDirective, Diagnostic> {
        self.parse_impl(source, Some(facts))?.strictly()
    }

    /// Parse and validate using compiler-owned on-demand semantic queries.
    pub fn parse_with_provider(
        &self,
        source: &str,
        facts: &impl SemanticFactProvider,
    ) -> Result<ParsedOpenAccDirective, Diagnostic> {
        self.parse_impl(source, Some(facts))?.strictly()
    }

    fn parse_impl(
        &self,
        source: &str,
        facts: Option<&impl SemanticFactProvider>,
    ) -> Result<ParsedOpenAccDirective, Diagnostic> {
        let openacc = parser::parse_openacc(source, self.config.source_form, self.config.host)
            .map_err(directive_error)?;
        let kind = openacc.kind();
        let language = self.config.host.language();
        let mut versions = CompatibleVersions {
            directive: kind.as_str(),
            versions: openacc_compatible_versions(openacc_directive_availability(kind), language),
            source: Span::entire(source),
            nonstandard: None,
        };
        versions.permit_directive(openacc_directive_parameter_availability(&openacc));
        for clause in openacc.clauses() {
            versions.permit_clause(
                clause.kind().as_str(),
                clause.span(),
                openacc_clause_syntax_availability(kind, clause),
            );
        }
        let (compatible_versions, unavailable) = versions.enforce(self.config.version_policy);
        let policy = self.config.version_policy;
        let span = Span::entire(source);
        let validity = match facts {
            Some(facts) => validate_openacc_with_facts(&openacc, policy, span, facts),
            None => validate_openacc(&openacc, policy, span),
        };

        Ok(ParsedOpenAccDirective {
            directive: openacc,
            compatible_versions,
            violation: unavailable.or(validity.err()),
        })
    }
}

/// OpenMP parse result with the standardized compatibility set for all syntax
/// in the directive.
#[derive(CLayout, Debug)]
pub struct ParsedOpenMpDirective {
    directive: OmpDirective,
    compatible_versions: VersionSet<OpenMpVersion>,
    /// The first rule of the specification that the directive breaks
    violation: Option<Diagnostic>,
}

impl ParsedOpenMpDirective {
    #[must_use]
    pub const fn directive(&self) -> &OmpDirective {
        &self.directive
    }

    #[must_use]
    pub const fn compatible_versions(&self) -> VersionSet<OpenMpVersion> {
        self.compatible_versions
    }

    /// The first rule of the specification that the directive breaks. Only
    /// `parse_leniently` returns a directive that breaks one.
    #[must_use]
    pub const fn violation(&self) -> Option<&Diagnostic> {
        self.violation.as_ref()
    }

    #[must_use]
    pub fn into_directive(self) -> OmpDirective {
        self.directive
    }

    fn strictly(mut self) -> Result<Self, Diagnostic> {
        match self.violation.take() {
            Some(violation) => Err(violation),
            None => Ok(self),
        }
    }
}

/// OpenACC parse result with the standardized compatibility set for all syntax
/// in the directive.
#[derive(CLayout, Debug)]
pub struct ParsedOpenAccDirective {
    directive: AccDirective,
    compatible_versions: VersionSet<OpenAccVersion>,
    /// The first rule of the specification that the directive breaks
    violation: Option<Diagnostic>,
}

impl ParsedOpenAccDirective {
    #[must_use]
    pub const fn directive(&self) -> &AccDirective {
        &self.directive
    }

    #[must_use]
    pub const fn compatible_versions(&self) -> VersionSet<OpenAccVersion> {
        self.compatible_versions
    }

    /// The first rule of the specification that the directive breaks. Only
    /// `parse_leniently` returns a directive that breaks one.
    #[must_use]
    pub const fn violation(&self) -> Option<&Diagnostic> {
        self.violation.as_ref()
    }

    #[must_use]
    pub fn into_directive(self) -> AccDirective {
        self.directive
    }

    fn strictly(mut self) -> Result<Self, Diagnostic> {
        match self.violation.take() {
            Some(violation) => Err(violation),
            None => Ok(self),
        }
    }
}

fn validate_host_source_form(
    host: HostLanguageProfile,
    source_form: SourceForm,
) -> Result<(), Diagnostic> {
    host.validate_source_form(source_form).map_err(|error| {
        Diagnostic::new(
            DiagnosticCode::IncompatibleSourceForm,
            Span::start_of(""),
            error.to_string(),
        )
    })
}

fn directive_error(error: DirectiveError) -> Diagnostic {
    let DirectiveError { part, error } = error;
    let code = match (&error.kind, part) {
        (ParseErrorKind::NoSentinel, _) => DiagnosticCode::InvalidSentinel,
        (ParseErrorKind::LineNotContinued, _) => DiagnosticCode::InvalidContinuation,
        (ParseErrorKind::Lexical(kind), _) => match kind {
            LexErrorKind::UnterminatedBlockComment => DiagnosticCode::UnterminatedComment,
            LexErrorKind::UnterminatedLiteral
            | LexErrorKind::InvalidEscape(_)
            | LexErrorKind::InvalidCharacterLiteral
            | LexErrorKind::InvalidNumber(_)
            | LexErrorKind::IntegerOverflow
            | LexErrorKind::UnsupportedLiteral(_) => DiagnosticCode::InvalidLiteral,
            LexErrorKind::UnexpectedCharacter(_)
            | LexErrorKind::UnsupportedOperator(_)
            | LexErrorKind::NotAvailableInProfile(_)
            | LexErrorKind::InternalInvariant(_) => DiagnosticCode::UnexpectedToken,
        },
        (_, Part::Name) => DiagnosticCode::InvalidDirective,
        (_, Part::Clauses) => DiagnosticCode::InvalidClause,
        (_, Part::Line | Part::Arguments | Part::End) => DiagnosticCode::UnexpectedToken,
    };
    Diagnostic::new(code, error.span, error.to_string())
}

/// The versions that have a directive with all parts seen so far
struct CompatibleVersions<V: DirectiveVersion> {
    directive: &'static str,
    versions: VersionSet<V>,
    source: Span,
    /// The first part that no version has
    nonstandard: Option<Diagnostic>,
}

impl<V: DirectiveVersion> CompatibleVersions<V> {
    fn permit_directive(&mut self, part: FeatureAvailability<V>) {
        self.permit(
            part,
            DiagnosticCode::InvalidDirective,
            self.source,
            "directive",
            self.directive,
        );
    }

    fn permit_clause(&mut self, clause: &'static str, span: Span, part: FeatureAvailability<V>) {
        self.permit(part, DiagnosticCode::InvalidClause, span, "clause", clause);
    }

    fn permit(
        &mut self,
        part: FeatureAvailability<V>,
        code: DiagnosticCode,
        span: Span,
        noun: &str,
        name: &str,
    ) {
        match part {
            FeatureAvailability::Standardized { introduced } => {
                self.versions = self.versions.intersection(VersionSet::since(introduced));
            }
            FeatureAvailability::Nonstandard { reason } => {
                self.versions = VersionSet::empty();
                self.nonstandard.get_or_insert_with(|| {
                    Diagnostic::new(
                        code,
                        span,
                        format!(
                            "{} {noun} {name:?} is not standardized: {reason}",
                            V::DIALECT
                        ),
                    )
                });
            }
        }
    }

    /// The versions, and what is wrong with them for the policy
    fn enforce(self, policy: VersionPolicy<V>) -> (VersionSet<V>, Option<Diagnostic>) {
        let Self {
            directive,
            versions,
            source,
            nonstandard,
        } = self;
        let dialect = V::DIALECT;
        let unavailable = match policy {
            VersionPolicy::Any if versions.is_empty() => format!(
                "{dialect} directive {directive:?} is not available for the configured host language"
            ),
            VersionPolicy::Exact(version) if !versions.contains(version) => format!(
                "{dialect} directive {directive:?} is not standardized in version {version}; compatible versions are {versions}"
            ),
            VersionPolicy::Any | VersionPolicy::Exact(_) => return (versions, nonstandard),
        };
        let unavailable = nonstandard.unwrap_or_else(|| {
            Diagnostic::new(DiagnosticCode::NotAvailableInVersion, source, unavailable)
        });
        (versions, Some(unavailable))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::version::{CStandard, FortranStandard};

    fn c23() -> HostLanguageProfile {
        HostLanguageProfile::C(CStandard::C23)
    }

    fn fortran2023() -> HostLanguageProfile {
        HostLanguageProfile::Fortran(FortranStandard::Fortran2023)
    }

    #[test]
    fn new_configuration_defaults_to_union_version_policy() {
        let omp = OpenMpConfig::new(c23(), SourceForm::Pragma).expect("valid C profile");
        let acc = OpenAccConfig::new(c23(), SourceForm::Pragma).expect("valid C profile");

        assert_eq!(omp.version_policy(), VersionPolicy::Any);
        assert_eq!(acc.version_policy(), VersionPolicy::Any);
    }

    #[test]
    fn configuration_rejects_incompatible_source_form() {
        let error = OpenMpConfig::new(c23(), SourceForm::FortranFree)
            .expect_err("C cannot use a Fortran sentinel");
        assert_eq!(error.code(), DiagnosticCode::IncompatibleSourceForm);
        assert!(error.primary_span().is_empty());

        let error = OpenAccConfig::new(fortran2023(), SourceForm::Pragma)
            .expect_err("Fortran cannot use pragma source form");
        assert_eq!(error.code(), DiagnosticCode::IncompatibleSourceForm);
    }

    #[test]
    fn any_policy_accepts_removed_historical_openmp_syntax() {
        let parser = OpenMpConfig::new(c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        let parsed = parser
            .parse("#pragma omp master")
            .expect("union policy must retain historical master syntax");

        assert!(parsed.compatible_versions().contains(OpenMpVersion::V1_0));
        assert!(parsed.compatible_versions().contains(OpenMpVersion::V5_2));
        assert!(parsed.compatible_versions().contains(OpenMpVersion::V6_0));
    }

    #[test]
    fn exact_policy_accepts_removed_historical_openmp_syntax() {
        let parser = OpenMpConfig::exact(OpenMpVersion::V6_0, c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        let parsed = parser
            .parse("#pragma omp master")
            .expect("OpenMP 6.0 mode must accept maintained historical syntax");
        assert!(parsed.compatible_versions().contains(OpenMpVersion::V6_0));
    }

    #[test]
    fn exact_policy_checks_directive_introduction() {
        let old = OpenMpConfig::exact(OpenMpVersion::V3_1, c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        let error = old
            .parse("#pragma omp target")
            .expect_err("target was not present in OpenMP 3.1");
        assert_eq!(error.code(), DiagnosticCode::NotAvailableInVersion);

        let current = OpenMpConfig::exact(OpenMpVersion::V4_0, c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        assert!(current.parse("#pragma omp target").is_ok());
    }

    #[test]
    fn language_specific_directive_is_rejected_in_wrong_host_language() {
        let c_parser = OpenMpConfig::new(c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        let error = c_parser
            .parse("#pragma omp do")
            .expect_err("OpenMP do is Fortran-only");
        assert_eq!(error.code(), DiagnosticCode::NotAvailableInVersion);

        let fortran_parser = OpenMpConfig::new(fortran2023(), SourceForm::FortranFree)
            .expect("valid configuration")
            .parser();
        assert!(fortran_parser.parse("!$omp do").is_ok());
    }

    #[test]
    fn openmp_six_underscore_spelling_keeps_its_introduction_version() {
        let old = OpenMpConfig::exact(OpenMpVersion::V5_2, c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        let error = old
            .parse("#pragma omp declare_target(x)")
            .expect_err("underscore directive spelling was introduced in OpenMP 6.0");
        assert_eq!(error.code(), DiagnosticCode::NotAvailableInVersion);

        let current = OpenMpConfig::exact(OpenMpVersion::V6_0, c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        let parsed = current
            .parse("#pragma omp declare_target(x)")
            .expect("OpenMP 6.0 underscore spelling must be accepted");
        assert_eq!(
            parsed.directive().kind(),
            crate::ast::OmpDirectiveKind::DeclareTarget
        );

        let historical = OpenMpConfig::exact(OpenMpVersion::V4_0, c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        assert!(historical.parse("#pragma omp declare target(x)").is_ok());
    }

    #[test]
    fn target_data_is_standardized_only_from_openmp_six() {
        let old = OpenMpConfig::exact(OpenMpVersion::V5_2, c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        let error = old
            .parse("#pragma omp target_data map(to: x)")
            .expect_err("target_data spelling was introduced in OpenMP 6.0");
        assert_eq!(error.code(), DiagnosticCode::NotAvailableInVersion);

        let current = OpenMpConfig::exact(OpenMpVersion::V6_0, c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        assert!(current.parse("#pragma omp target_data map(to: x)").is_ok());
    }

    #[test]
    fn compact_openmp_names_are_fortran_only() {
        for source_form in [SourceForm::FortranFree, SourceForm::FortranFixed] {
            let parser = OpenMpConfig::exact(OpenMpVersion::V4_0, fortran2023(), source_form)
                .expect("valid Fortran configuration")
                .parser();
            assert!(parser.parse("!$omp cancellationpoint parallel").is_ok());
        }

        let c_parser = OpenMpConfig::new(c23(), SourceForm::Pragma)
            .expect("valid C configuration")
            .parser();
        assert!(
            c_parser
                .parse("#pragma omp cancellationpoint parallel")
                .is_err()
        );
    }

    #[test]
    fn names_that_only_look_like_directives_are_refused() {
        let parser = OpenMpConfig::new(c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        for (source, code, part) in [
            (
                "#pragma omp target data composite",
                DiagnosticCode::InvalidClause,
                "composite",
            ),
            (
                "#pragma omp end target enter data",
                DiagnosticCode::InvalidClause,
                "enter",
            ),
            (
                "#pragma omp end private(x)",
                DiagnosticCode::InvalidDirective,
                "end",
            ),
        ] {
            let error = parser.parse(source).expect_err("no such directive");
            assert_eq!(error.code(), code, "{source}");
            assert_eq!(error.primary_span().slice(source), Ok(part));
        }
    }

    #[test]
    fn openacc_exact_policy_checks_introduction() {
        let old = OpenAccConfig::exact(OpenAccVersion::V2_5, c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        let error = old
            .parse("#pragma acc serial")
            .expect_err("serial was introduced after OpenACC 2.5");
        assert_eq!(error.code(), DiagnosticCode::NotAvailableInVersion);

        let newer = OpenAccConfig::exact(OpenAccVersion::V2_6, c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        assert!(newer.parse("#pragma acc serial").is_ok());
    }

    #[test]
    fn malformed_input_returns_one_checked_diagnostic() {
        let parser = OpenMpConfig::new(c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        let source = "#pragma omp definitely_not_a_directive";
        let error = parser
            .parse(source)
            .expect_err("unknown directive must be rejected");

        assert_eq!(error.code(), DiagnosticCode::InvalidDirective);
        assert_eq!(
            error.primary_span().slice(source),
            Ok("definitely_not_a_directive")
        );
        assert!(error.related_spans().is_empty());
    }

    #[test]
    fn a_broken_rule_does_not_hide_the_directive() {
        let parser = OpenMpConfig::new(c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        let source = "#pragma omp target map(x) shared(y)";
        let parsed = parser.parse_leniently(source).expect("two clauses");
        assert_eq!(parsed.directive().clauses().len(), 2);
        let violation = parsed.violation().expect("target has no shared clause");
        assert_eq!(violation.code(), DiagnosticCode::ClauseNotAllowed);
        assert_eq!(violation.primary_span().slice(source), Ok("shared"));
        assert_eq!(parser.parse(source).as_ref().err(), Some(violation));

        let parsed = parser
            .parse_leniently("#pragma omp target map(x)")
            .expect("a clause");
        assert_eq!(parsed.violation(), None);
        parser
            .parse_leniently("#pragma omp target map(")
            .expect_err("no list");
    }

    #[test]
    fn a_missing_version_does_not_hide_the_directive() {
        let source = "#pragma omp taskwait nowait";
        let parser = OpenMpConfig::new(c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .with_version_policy(VersionPolicy::Exact(OpenMpVersion::V4_5))
            .parser();
        let parsed = parser.parse_leniently(source).expect("a clause");
        assert_eq!(parsed.directive().clauses().len(), 1);
        assert!(parsed.compatible_versions().contains(OpenMpVersion::V5_1));
        let violation = parsed.violation().expect("OpenMP 4.5 lacks the clause");
        assert_eq!(violation.code(), DiagnosticCode::NotAvailableInVersion);
        assert_eq!(parser.parse(source).as_ref().err(), Some(violation));

        let source = "#pragma acc init if(x)";
        let parser = OpenAccConfig::new(c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .with_version_policy(VersionPolicy::Exact(OpenAccVersion::V2_0))
            .parser();
        let parsed = parser.parse_leniently(source).expect("a clause");
        assert_eq!(parsed.directive().clauses().len(), 1);
        let violation = parsed.violation().expect("OpenACC 2.0 lacks the clause");
        assert_eq!(violation.code(), DiagnosticCode::NotAvailableInVersion);
        assert_eq!(parser.parse(source).as_ref().err(), Some(violation));
    }

    #[test]
    fn a_broken_rule_of_openacc_does_not_hide_the_directive() {
        let parser = OpenAccConfig::new(c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        let source = "#pragma acc data copy(x) seq";
        let parsed = parser.parse_leniently(source).expect("two clauses");
        assert_eq!(parsed.directive().clauses().len(), 2);
        let violation = parsed.violation().expect("data has no seq clause");
        assert_eq!(violation.code(), DiagnosticCode::ClauseNotAllowed);
        assert_eq!(violation.primary_span().slice(source), Ok("seq"));
        assert_eq!(parser.parse(source).as_ref().err(), Some(violation));
    }

    #[test]
    fn parser_accepts_on_demand_semantic_fact_providers() {
        struct PositiveIntegerProvider;

        impl crate::validation::SemanticFactProvider for PositiveIntegerProvider {
            fn positive_integer_expression(
                &self,
                _site: crate::validation::OmpExpressionSite,
            ) -> Option<bool> {
                Some(true)
            }
        }

        let parser = OpenMpConfig::new(c23(), SourceForm::Pragma)
            .expect("valid configuration")
            .parser();
        parser
            .parse_with_provider(
                "#pragma omp parallel num_threads(runtime_count)",
                &PositiveIntegerProvider,
            )
            .expect("provider query should satisfy the required semantic fact");
    }
}
