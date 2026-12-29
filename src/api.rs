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
//! Errors of the parser point at the token that does not fit.  All other
//! diagnostics cover the complete input.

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
        self.parse_impl(source, None::<&SemanticFacts>)
    }

    /// Parse and validate with semantic facts supplied by the embedding compiler.
    /// Every required fact must be present; missing facts are hard errors.
    pub fn parse_with_facts(
        &self,
        source: &str,
        facts: &SemanticFacts,
    ) -> Result<ParsedOpenMpDirective, Diagnostic> {
        self.parse_impl(source, Some(facts))
    }

    /// Parse and validate using compiler-owned on-demand semantic queries.
    pub fn parse_with_provider(
        &self,
        source: &str,
        facts: &impl SemanticFactProvider,
    ) -> Result<ParsedOpenMpDirective, Diagnostic> {
        self.parse_impl(source, Some(facts))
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
        };
        versions.permit_directive(openmp_directive_spelling_availability(&openmp, language))?;
        for clause in openmp.clauses() {
            versions.permit_clause(
                clause.kind().as_str(),
                openmp_clause_syntax_availability(kind, clause, language),
            )?;
        }
        let compatible_versions = versions.enforce(self.config.version_policy)?;
        match facts {
            Some(facts) => validate_openmp_with_facts(
                &openmp,
                self.config.version_policy,
                Span::entire(source),
                facts,
            )?,
            None => validate_openmp(&openmp, self.config.version_policy, Span::entire(source))?,
        }

        Ok(ParsedOpenMpDirective {
            directive: openmp,
            compatible_versions,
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
        self.parse_impl(source, None::<&SemanticFacts>)
    }

    /// Parse and validate with semantic facts supplied by the embedding compiler.
    /// Every required fact must be present; missing facts are hard errors.
    pub fn parse_with_facts(
        &self,
        source: &str,
        facts: &SemanticFacts,
    ) -> Result<ParsedOpenAccDirective, Diagnostic> {
        self.parse_impl(source, Some(facts))
    }

    /// Parse and validate using compiler-owned on-demand semantic queries.
    pub fn parse_with_provider(
        &self,
        source: &str,
        facts: &impl SemanticFactProvider,
    ) -> Result<ParsedOpenAccDirective, Diagnostic> {
        self.parse_impl(source, Some(facts))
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
        };
        versions.permit_directive(openacc_directive_parameter_availability(&openacc))?;
        for clause in openacc.clauses() {
            versions.permit_clause(
                clause.kind().as_str(),
                openacc_clause_syntax_availability(kind, clause),
            )?;
        }
        let compatible_versions = versions.enforce(self.config.version_policy)?;
        match facts {
            Some(facts) => validate_openacc_with_facts(
                &openacc,
                self.config.version_policy,
                Span::entire(source),
                facts,
            )?,
            None => validate_openacc(&openacc, self.config.version_policy, Span::entire(source))?,
        }

        Ok(ParsedOpenAccDirective {
            directive: openacc,
            compatible_versions,
        })
    }
}

/// OpenMP parse result with the standardized compatibility set for all syntax
/// in the directive.
#[derive(CLayout, Debug)]
pub struct ParsedOpenMpDirective {
    directive: OmpDirective,
    compatible_versions: VersionSet<OpenMpVersion>,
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

    #[must_use]
    pub fn into_directive(self) -> OmpDirective {
        self.directive
    }
}

/// OpenACC parse result with the standardized compatibility set for all syntax
/// in the directive.
#[derive(CLayout, Debug)]
pub struct ParsedOpenAccDirective {
    directive: AccDirective,
    compatible_versions: VersionSet<OpenAccVersion>,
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

    #[must_use]
    pub fn into_directive(self) -> AccDirective {
        self.directive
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
}

impl<V: DirectiveVersion> CompatibleVersions<V> {
    fn permit_directive(&mut self, part: FeatureAvailability<V>) -> Result<(), Diagnostic> {
        self.permit(
            part,
            DiagnosticCode::InvalidDirective,
            "directive",
            self.directive,
        )
    }

    fn permit_clause(
        &mut self,
        clause: &'static str,
        part: FeatureAvailability<V>,
    ) -> Result<(), Diagnostic> {
        self.permit(part, DiagnosticCode::InvalidClause, "clause", clause)
    }

    fn permit(
        &mut self,
        part: FeatureAvailability<V>,
        code: DiagnosticCode,
        noun: &str,
        name: &str,
    ) -> Result<(), Diagnostic> {
        match part {
            FeatureAvailability::Standardized { introduced } => {
                self.versions = self.versions.intersection(VersionSet::since(introduced));
                Ok(())
            }
            FeatureAvailability::Nonstandard { reason } => Err(Diagnostic::new(
                code,
                self.source,
                format!(
                    "{} {noun} {name:?} is not standardized: {reason}",
                    V::DIALECT
                ),
            )),
        }
    }

    fn enforce(self, policy: VersionPolicy<V>) -> Result<VersionSet<V>, Diagnostic> {
        let Self {
            directive,
            versions,
            source,
        } = self;
        let dialect = V::DIALECT;
        let message = match policy {
            VersionPolicy::Any if versions.is_empty() => format!(
                "{dialect} directive {directive:?} is not available for the configured host language"
            ),
            VersionPolicy::Exact(version) if !versions.contains(version) => format!(
                "{dialect} directive {directive:?} is not standardized in version {version}; compatible versions are {versions}"
            ),
            VersionPolicy::Any | VersionPolicy::Exact(_) => return Ok(versions),
        };
        Err(Diagnostic::new(
            DiagnosticCode::NotAvailableInVersion,
            source,
            message,
        ))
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
