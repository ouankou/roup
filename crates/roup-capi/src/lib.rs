//! The C interface of the ROUP parser.
//!
//! C gets the trees of the parser as they are, as structs, enums and tagged
//! unions (see [`roup::c_layout`]). One call parses a directive, and one frees
//! the result. There is no other state. Only the module `boundary` contains
//! unsafe code.
//!
//! `include/roup.h` is generated from the Rust types; see `tests/c_interface`.

#![deny(unsafe_code)]

use std::ffi::c_uint;

use roup::api::{OpenAccConfig, OpenMpConfig, ParsedOpenAccDirective, ParsedOpenMpDirective};
use roup::c_layout::{CEnum, CLayout, Memory};
use roup::diagnostic::{Diagnostic, DiagnosticCode};
use roup::source::Span;
use roup::version::{
    CStandard, CppStandard, DirectiveVersion, FortranStandard, HostLanguageProfile, SourceForm,
    VersionPolicy,
};

#[allow(unsafe_code)]
mod boundary;

pub use boundary::{roup_free, roup_parse_openacc, roup_parse_openmp};

/// What the parser found. Exactly one of the pointers is not null.
///
/// A directive that breaks a rule of the specification is no error: its
/// `violation` tells the first one. An argument that means nothing, such as
/// `collapse(0)`, is an error.
#[derive(CLayout, Debug)]
pub struct ParseResult {
    openmp: Option<ParsedOpenMpDirective>,
    openacc: Option<ParsedOpenAccDirective>,
    error: Option<Diagnostic>,
}

/// The language of the source around a directive.
#[derive(CLayout, Clone, Copy, Debug)]
pub enum HostStandard {
    C89,
    C99,
    C11,
    C18,
    C23,
    Cpp98,
    Cpp11,
    Cpp14,
    Cpp17,
    Cpp20,
    Cpp23,
    Fortran77,
    Fortran90,
    Fortran95,
    Fortran2003,
    Fortran2008,
    Fortran2018,
    Fortran2023,
}

impl HostStandard {
    #[must_use]
    pub const fn profile(self) -> HostLanguageProfile {
        use HostLanguageProfile::{C, Cpp, Fortran};
        match self {
            Self::C89 => C(CStandard::C89),
            Self::C99 => C(CStandard::C99),
            Self::C11 => C(CStandard::C11),
            Self::C18 => C(CStandard::C18),
            Self::C23 => C(CStandard::C23),
            Self::Cpp98 => Cpp(CppStandard::Cpp98),
            Self::Cpp11 => Cpp(CppStandard::Cpp11),
            Self::Cpp14 => Cpp(CppStandard::Cpp14),
            Self::Cpp17 => Cpp(CppStandard::Cpp17),
            Self::Cpp20 => Cpp(CppStandard::Cpp20),
            Self::Cpp23 => Cpp(CppStandard::Cpp23),
            Self::Fortran77 => Fortran(FortranStandard::Fortran77),
            Self::Fortran90 => Fortran(FortranStandard::Fortran90),
            Self::Fortran95 => Fortran(FortranStandard::Fortran95),
            Self::Fortran2003 => Fortran(FortranStandard::Fortran2003),
            Self::Fortran2008 => Fortran(FortranStandard::Fortran2008),
            Self::Fortran2018 => Fortran(FortranStandard::Fortran2018),
            Self::Fortran2023 => Fortran(FortranStandard::Fortran2023),
        }
    }
}

/// The arguments of the functions as C gives them
struct Request<'source> {
    source: &'source [u8],
    host: c_uint,
    source_form: c_uint,
    /// The only version that is allowed
    version: Option<c_uint>,
}

/// The arguments after a check
struct Checked<'source, V> {
    source: &'source str,
    host: HostLanguageProfile,
    source_form: SourceForm,
    versions: VersionPolicy<V>,
}

impl<'source> Request<'source> {
    fn check<V: DirectiveVersion + CEnum>(&self) -> Result<Checked<'source, V>, Diagnostic> {
        let source = str::from_utf8(self.source).map_err(|error| {
            let valid = str::from_utf8(&self.source[..error.valid_up_to()]).unwrap_or_default();
            let end = Span::new(valid, valid.len(), valid.len());
            Diagnostic::new(
                DiagnosticCode::InvalidEncoding,
                end.expect("the end is a position of the text"),
                "the source is not encoded in UTF-8",
            )
        })?;
        Ok(Checked {
            source,
            host: argument::<HostStandard>(self.host, "host standard")?.profile(),
            source_form: argument(self.source_form, "source form")?,
            versions: match self.version {
                Some(version) => VersionPolicy::Exact(argument(version, "version")?),
                None => VersionPolicy::Any,
            },
        })
    }

    fn parse_openmp(&self) -> Result<ParsedOpenMpDirective, Diagnostic> {
        let request = self.check()?;
        OpenMpConfig::new(request.host, request.source_form)?
            .with_version_policy(request.versions)
            .parser()
            .parse_leniently(request.source)
    }

    fn parse_openacc(&self) -> Result<ParsedOpenAccDirective, Diagnostic> {
        let request = self.check()?;
        OpenAccConfig::new(request.host, request.source_form)?
            .with_version_policy(request.versions)
            .parser()
            .parse_leniently(request.source)
    }
}

/// Reads an argument of an enum type.
fn argument<T: CEnum>(number: c_uint, name: &str) -> Result<T, Diagnostic> {
    T::from_c(number).ok_or_else(|| {
        Diagnostic::new(
            DiagnosticCode::InvalidConfiguration,
            Span::new("", 0, 0).expect("the start is a position of the text"),
            format!("there is no {name} with the number {number}"),
        )
    })
}

impl From<Result<ParsedOpenMpDirective, Diagnostic>> for ParseResult {
    fn from(result: Result<ParsedOpenMpDirective, Diagnostic>) -> Self {
        let (openmp, error) = match result {
            Ok(directive) => (Some(directive), None),
            Err(error) => (None, Some(error)),
        };
        Self {
            openmp,
            openacc: None,
            error,
        }
    }
}

impl From<Result<ParsedOpenAccDirective, Diagnostic>> for ParseResult {
    fn from(result: Result<ParsedOpenAccDirective, Diagnostic>) -> Self {
        let (openacc, error) = match result {
            Ok(directive) => (Some(directive), None),
            Err(error) => (None, Some(error)),
        };
        Self {
            openmp: None,
            openacc,
            error,
        }
    }
}

/// A result for C with everything that it points to
#[repr(C)]
struct Answer {
    /// C gets a pointer to this field, which is also one to the answer.
    result: CParseResult,
    memory: Memory,
}

type CParseResult = <ParseResult as CLayout>::C;

impl Answer {
    fn new(result: &ParseResult) -> Self {
        let mut memory = Memory::default();
        Self {
            result: result.to_c(&mut memory),
            memory,
        }
    }
}
