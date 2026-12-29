//! Types of C and C++.

use super::name::NameContext;
use super::{Context, ParseError, ParseErrorKind, Parser, TypeError};
use crate::host::ast::{Expr, HostLanguage, Identifier, NameRoot, QualifiedName};
use crate::host::lexer::TokenKind;
use crate::host::types::{
    CArrayBound, CExceptionSpecification, CFunctionType, CParameter, CParameters, CQualifiers,
    CReferenceQualifier, CType, CTypeKeyword, CTypeKind, FundamentalType, TypeofOperator,
};
use crate::keyword::Keyword;
use crate::source::Span;
use crate::version::{CStandard, CppStandard, HostLanguageProfile};

/// Whether a declarator names what it declares
#[derive(Clone, Copy, PartialEq, Eq)]
enum DeclaredName {
    None,
    Optional,
}

/// A step from a declared name to the type at the front of the declaration
enum Derivation {
    Pointer(CQualifiers),
    MemberPointer {
        class: QualifiedName,
        qualifiers: CQualifiers,
    },
    Reference {
        is_rvalue: bool,
    },
    Array(CArrayBound),
    Function {
        parameters: CParameters,
        qualifiers: CQualifiers,
        reference: Option<CReferenceQualifier>,
        exceptions: CExceptionSpecification,
    },
}

#[derive(Default)]
struct Declarator {
    /// From the name outwards
    derivations: Vec<(Span, Derivation)>,
    name: Option<Identifier>,
}

impl Declarator {
    fn apply(self, mut result: CType) -> Result<(CType, Option<Identifier>), ParseError> {
        for (span, derivation) in self.derivations.into_iter().rev() {
            result = derivation.apply(result).map_err(|error| ParseError {
                span,
                kind: ParseErrorKind::InvalidType(error),
            })?;
        }
        Ok((result, self.name))
    }
}

impl Derivation {
    fn apply(self, to: CType) -> Result<CType, TypeError> {
        let error = match (&self, &to.kind) {
            (Self::Pointer(_) | Self::MemberPointer { .. }, CTypeKind::Reference { .. }) => {
                Some(TypeError::PointerToReference)
            }
            (Self::Reference { .. }, CTypeKind::Reference { .. }) => {
                Some(TypeError::ReferenceToReference)
            }
            (Self::Reference { .. }, CTypeKind::Fundamental(FundamentalType::Void)) => {
                Some(TypeError::ReferenceToVoid)
            }
            (Self::Array(_), CTypeKind::Reference { .. }) => Some(TypeError::ArrayOfReferences),
            (Self::Array(_), CTypeKind::Function(_)) => Some(TypeError::ArrayOfFunctions),
            (Self::Array(_), CTypeKind::Fundamental(FundamentalType::Void)) => {
                Some(TypeError::ArrayOfVoid)
            }
            (
                Self::Array(_),
                CTypeKind::Array {
                    bound: CArrayBound::Unspecified,
                    ..
                },
            ) => Some(TypeError::ArrayOfUnboundedArrays),
            (Self::Function { .. }, CTypeKind::Array { .. }) => {
                Some(TypeError::FunctionReturnsArray)
            }
            (Self::Function { .. }, CTypeKind::Function(_)) => {
                Some(TypeError::FunctionReturnsFunction)
            }
            _ => None,
        };
        if let Some(error) = error {
            return Err(error);
        }
        let to = Box::new(to);
        Ok(match self {
            Self::Pointer(qualifiers) => CType {
                qualifiers,
                kind: CTypeKind::Pointer(to),
            },
            Self::MemberPointer { class, qualifiers } => CType {
                qualifiers,
                kind: CTypeKind::MemberPointer { class, pointee: to },
            },
            Self::Reference { is_rvalue } => CTypeKind::Reference {
                is_rvalue,
                referent: to,
            }
            .into(),
            Self::Array(bound) => CTypeKind::Array { element: to, bound }.into(),
            Self::Function {
                parameters,
                qualifiers,
                reference,
                exceptions,
            } => CTypeKind::Function(Box::new(CFunctionType {
                result: *to,
                parameters,
                qualifiers,
                reference,
                exceptions,
            }))
            .into(),
        })
    }
}

/// The keywords that name a fundamental type together, in any order
#[derive(Default)]
struct FundamentalSpecifiers {
    base: Option<FundamentalType>,
    is_unsigned: Option<bool>,
    length: Length,
    domain: Option<Domain>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Length {
    #[default]
    Default,
    Short,
    Long,
    LongLong,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Domain {
    Complex,
    Imaginary,
}

impl FundamentalSpecifiers {
    fn is_empty(&self) -> bool {
        self.base.is_none()
            && self.is_unsigned.is_none()
            && self.length == Length::Default
            && self.domain.is_none()
    }

    /// Returns whether the keyword fits those before it.
    fn add(&mut self, keyword: Keyword) -> bool {
        use Keyword as K;

        fn set<T>(place: &mut Option<T>, value: T) -> bool {
            place.replace(value).is_none()
        }
        match keyword {
            K::Signed => set(&mut self.is_unsigned, false),
            K::Unsigned => set(&mut self.is_unsigned, true),
            K::Short if self.length == Length::Default => {
                self.length = Length::Short;
                true
            }
            K::Long if matches!(self.length, Length::Default | Length::Long) => {
                self.length = if self.length == Length::Long {
                    Length::LongLong
                } else {
                    Length::Long
                };
                true
            }
            K::CComplex => set(&mut self.domain, Domain::Complex),
            K::CImaginary => set(&mut self.domain, Domain::Imaginary),
            _ => Self::base(keyword).is_some_and(|base| set(&mut self.base, base)),
        }
    }

    const fn base(keyword: Keyword) -> Option<FundamentalType> {
        use FundamentalType as T;
        use Keyword as K;

        Some(match keyword {
            K::Void => T::Void,
            K::Bool | K::CBool => T::Bool,
            K::Char => T::Char,
            K::WcharT => T::WcharT,
            K::Char8T => T::Char8,
            K::Char16T => T::Char16,
            K::Char32T => T::Char32,
            K::Int => T::Int,
            K::GnuInt128 => T::Int128,
            K::Float => T::Float,
            K::Double => T::Double,
            K::CDecimal32 => T::Decimal32,
            K::CDecimal64 => T::Decimal64,
            K::CDecimal128 => T::Decimal128,
            _ => return None,
        })
    }

    const fn is_specifier(keyword: Keyword) -> bool {
        use Keyword as K;

        Self::base(keyword).is_some()
            || matches!(
                keyword,
                K::Signed | K::Unsigned | K::Short | K::Long | K::CComplex | K::CImaginary
            )
    }

    fn resolve(&self) -> Option<CTypeKind> {
        use FundamentalType as T;

        let is_unsigned = self.is_unsigned == Some(true);
        let base = match self.base {
            None if self.is_unsigned.is_none() && self.length == Length::Default => T::Double,
            None => T::Int,
            Some(base) => base,
        };
        let resolved = match (base, self.length) {
            (T::Int, length) => match (length, is_unsigned) {
                (Length::Default, false) => T::Int,
                (Length::Default, true) => T::UnsignedInt,
                (Length::Short, false) => T::Short,
                (Length::Short, true) => T::UnsignedShort,
                (Length::Long, false) => T::Long,
                (Length::Long, true) => T::UnsignedLong,
                (Length::LongLong, false) => T::LongLong,
                (Length::LongLong, true) => T::UnsignedLongLong,
            },
            (T::Char, Length::Default) => match self.is_unsigned {
                None => T::Char,
                Some(false) => T::SignedChar,
                Some(true) => T::UnsignedChar,
            },
            (T::Int128, Length::Default) if is_unsigned => T::UnsignedInt128,
            (T::Int128, Length::Default) => T::Int128,
            (T::Double, Length::Long) if self.is_unsigned.is_none() => T::LongDouble,
            (base, Length::Default) if self.is_unsigned.is_none() => base,
            _ => return None,
        };
        Some(match self.domain {
            None => CTypeKind::Fundamental(resolved),
            Some(_) if matches!(resolved, T::Void | T::Bool) => return None,
            Some(Domain::Complex) => CTypeKind::ComplexNumber(resolved),
            Some(Domain::Imaginary) => CTypeKind::ImaginaryNumber(resolved),
        })
    }
}

impl Parser<'_> {
    pub(super) fn c_type(&mut self) -> Result<CType, ParseError> {
        let base = self.specified_type()?;
        let (result, _) = self.declarator(DeclaredName::None)?.apply(base)?;
        Ok(result)
    }

    /// The type in front of the name of a variable, which is not an array or a
    /// function
    pub(super) fn c_type_of_variable(&mut self) -> Result<CType, ParseError> {
        let base = self.specified_type()?;
        let mut derivations = self.pointer_operators()?;
        derivations.reverse();
        let declarator = Declarator {
            derivations,
            name: None,
        };
        let (result, _) = declarator.apply(base)?;
        Ok(result)
    }

    /// The type at the start of `int(value)` or `int{value}`, if one is there.
    /// Only a single word can name it.
    pub(super) fn type_to_construct(&mut self) -> Result<Option<CType>, ParseError> {
        if self.at_reserved(Keyword::Decltype) {
            return Ok(Some(self.decltype(NameContext::Expression)?.into()));
        }
        let is_type = self.at_reserved(Keyword::Typename)
            || self.specifier_with_operand()?.is_some()
            || matches!(
                self.next_kind(),
                TokenKind::LeftParen | TokenKind::LeftBrace
            ) && self
                .specifier_keyword()
                .is_some_and(FundamentalSpecifiers::is_specifier);
        Ok(if is_type {
            Some(self.specified_type()?)
        } else {
            None
        })
    }

    /// The type that the specifiers at the front of a declaration name
    fn specified_type(&mut self) -> Result<CType, ParseError> {
        let start = self.span();
        let mut qualifiers = CQualifiers::default();
        let mut words = FundamentalSpecifiers::default();
        let mut width = None;
        let mut named: Option<CTypeKind> = None;
        loop {
            if self.eat_qualifier(&mut qualifiers)? {
                continue;
            }
            let has_type = named.is_some() || width.is_some() || !words.is_empty();
            if let Some(keyword) = self.specifier_with_operand()? {
                let is_width = keyword == Keyword::CBitInt;
                let is_repeated = named.is_some()
                    || width.is_some()
                    || !words.is_empty() && !(is_width && words.is_sign());
                if is_repeated {
                    return Err(self.invalid(TypeError::ConflictingSpecifiers));
                }
                match keyword {
                    Keyword::CBitInt => {
                        self.advance();
                        width = Some(Box::new(self.parenthesized(Self::constant_expression)?));
                    }
                    Keyword::CAtomic => named = Some(self.atomic_type(&mut qualifiers)?),
                    Keyword::Decltype => named = Some(self.decltype(NameContext::Type)?),
                    _ => named = Some(self.type_of(keyword)?),
                }
                continue;
            }
            let keyword = self.specifier_keyword();
            if let Some(keyword) = keyword.filter(|word| FundamentalSpecifiers::is_specifier(*word))
            {
                if named.is_some() || !words.add(keyword) {
                    return Err(self.invalid(TypeError::ConflictingSpecifiers));
                }
                if words.length == Length::LongLong && !self.has_long_long() {
                    return Err(self.error(ParseErrorKind::NotAvailableInProfile("long long type")));
                }
                self.advance();
                continue;
            }
            let introducer = keyword.and_then(type_keyword);
            let is_name = self.kind().name().is_some()
                || self.at(&TokenKind::Scope) && *self.next_kind() != TokenKind::Star;
            if introducer.is_none() && !is_name || has_type && introducer.is_none() {
                break;
            }
            if has_type {
                return Err(self.invalid(TypeError::ConflictingSpecifiers));
            }
            if introducer.is_some() {
                self.advance();
            }
            let name = self.qualified_name(NameContext::Type)?;
            if introducer == Some(CTypeKeyword::Typename)
                && name.root == NameRoot::Local
                && name.segments.len() == 1
            {
                return Err(self.invalid(TypeError::UnqualifiedTypename));
            }
            named = Some(CTypeKind::Named {
                keyword: introducer,
                name,
            });
        }
        let kind = match (named, width) {
            (Some(named), _) => named,
            (None, Some(width)) if words.is_sign() => CTypeKind::BitInt {
                is_unsigned: words.is_unsigned == Some(true),
                width,
            },
            (None, None) if words.is_empty() => return Err(self.unexpected("type name")),
            (None, None) => match words.resolve() {
                Some(kind) => kind,
                None => return Err(conflict(self.through(start))),
            },
            (None, Some(_)) => return Err(conflict(self.through(start))),
        };
        Ok(CType { qualifiers, kind })
    }

    /// A keyword that can be a part of a type. The implementations have the
    /// words with leading underscores in all standards.
    fn specifier_keyword(&self) -> Option<Keyword> {
        use Keyword as K;

        let word = self.word()?;
        word.keyword().filter(|keyword| {
            word.is_reserved()
                || matches!(
                    keyword,
                    K::CBool
                        | K::CComplex
                        | K::CImaginary
                        | K::CDecimal32
                        | K::CDecimal64
                        | K::CDecimal128
                        | K::GnuRestrict
                        | K::GnuRestrictUnderscored
                )
        })
    }

    /// A keyword that names a type together with the operand in parentheses
    /// after it
    fn specifier_with_operand(&self) -> Result<Option<Keyword>, ParseError> {
        use Keyword as K;

        let Some(word) = self
            .word()
            .filter(|_| *self.next_kind() == TokenKind::LeftParen)
        else {
            return Ok(None);
        };
        let is_cpp = self.language == HostLanguage::Cpp;
        let (keyword, feature) = match word.keyword() {
            // Every compiler has them as an extension.
            Some(keyword @ (K::GnuTypeof | K::GnuTypeofUnderscored)) => return Ok(Some(keyword)),
            Some(keyword @ (K::Typeof | K::TypeofUnqual)) if is_cpp => return Ok(Some(keyword)),
            Some(keyword @ K::Typeof) => (keyword, "typeof type specifier"),
            Some(keyword @ K::TypeofUnqual) => (keyword, "typeof_unqual type specifier"),
            Some(keyword @ K::CAtomic) => (keyword, "_Atomic type specifier"),
            Some(keyword @ K::CBitInt) => (keyword, "_BitInt type specifier"),
            Some(keyword @ K::Decltype) if is_cpp => (keyword, "decltype type specifier"),
            _ => return Ok(None),
        };
        if word.is_reserved() {
            Ok(Some(keyword))
        } else {
            Err(self.error(ParseErrorKind::NotAvailableInProfile(feature)))
        }
    }

    fn atomic_type(&mut self, qualifiers: &mut CQualifiers) -> Result<CTypeKind, ParseError> {
        if qualifiers.is_atomic {
            return Err(self.invalid(TypeError::RepeatedQualifier));
        }
        self.advance();
        let start = self.span();
        let atomic = self.nested(|parser| parser.parenthesized(Self::c_type))?;
        if !atomic.qualifiers.is_empty()
            || matches!(
                atomic.kind,
                CTypeKind::Array { .. } | CTypeKind::Function(_)
            )
        {
            return Err(ParseError {
                span: self.through(start),
                kind: ParseErrorKind::InvalidType(TypeError::QualifiedAtomic),
            });
        }
        qualifiers.is_atomic = true;
        Ok(atomic.kind)
    }

    fn type_of(&mut self, keyword: Keyword) -> Result<CTypeKind, ParseError> {
        self.advance();
        Ok(CTypeKind::Typeof {
            operator: match keyword {
                Keyword::Typeof => TypeofOperator::Typeof,
                Keyword::TypeofUnqual => TypeofOperator::TypeofUnqual,
                _ => TypeofOperator::GnuTypeof,
            },
            operand: Box::new(
                self.parenthesized(|parser| parser.type_or_expression(Context::Parentheses))?,
            ),
        })
    }

    fn decltype(&mut self, context: NameContext) -> Result<CTypeKind, ParseError> {
        self.advance();
        let operand = Box::new(self.parenthesized(Self::expression)?);
        Ok(
            if self.at(&TokenKind::Scope) && *self.next_kind() != TokenKind::Star {
                self.advance();
                CTypeKind::Named {
                    keyword: None,
                    name: self.name_from(NameRoot::Decltype(operand), context)?,
                }
            } else {
                CTypeKind::Decltype(operand)
            },
        )
    }

    fn eat_qualifier(&mut self, qualifiers: &mut CQualifiers) -> Result<bool, ParseError> {
        let qualifier = match self.specifier_keyword() {
            Some(Keyword::Const) => &mut qualifiers.is_const,
            Some(Keyword::Volatile) => &mut qualifiers.is_volatile,
            Some(Keyword::Restrict | Keyword::GnuRestrict | Keyword::GnuRestrictUnderscored) => {
                &mut qualifiers.is_restrict
            }
            Some(Keyword::CAtomic) if *self.next_kind() != TokenKind::LeftParen => {
                &mut qualifiers.is_atomic
            }
            _ => return Ok(false),
        };
        let can_repeat =
            matches!(self.profile, HostLanguageProfile::C(standard) if standard >= CStandard::C99);
        if std::mem::replace(qualifier, true) && !can_repeat {
            return Err(self.invalid(TypeError::RepeatedQualifier));
        }
        self.advance();
        Ok(true)
    }

    fn qualifiers(&mut self) -> Result<CQualifiers, ParseError> {
        let mut qualifiers = CQualifiers::default();
        while self.eat_qualifier(&mut qualifiers)? {}
        Ok(qualifiers)
    }

    fn declarator(&mut self, name: DeclaredName) -> Result<Declarator, ParseError> {
        let operators = self.pointer_operators()?;
        let mut result = if self.at(&TokenKind::LeftParen) && self.at_nested_declarator()? {
            self.nested(|parser| parser.parenthesized(|parser| parser.declarator(name)))?
        } else {
            Declarator {
                derivations: Vec::new(),
                name: match name {
                    DeclaredName::None => None,
                    DeclaredName::Optional => {
                        let name = self.kind().name().cloned();
                        if name.is_some() {
                            self.advance();
                        }
                        name
                    }
                },
            }
        };
        loop {
            let start = self.span();
            let derivation = match self.kind() {
                TokenKind::LeftBracket => Derivation::Array(self.bracketed(Self::array_bound)?),
                TokenKind::LeftParen => self.function()?,
                _ => break,
            };
            result.derivations.push((self.through(start), derivation));
        }
        result.derivations.extend(operators.into_iter().rev());
        Ok(result)
    }

    /// Whether `(` groups a declarator instead of starting parameters
    fn at_nested_declarator(&mut self) -> Result<bool, ParseError> {
        let start = self.place;
        self.advance();
        let is_declarator = matches!(
            self.kind(),
            TokenKind::LeftParen
                | TokenKind::LeftBracket
                | TokenKind::Star
                | TokenKind::Ampersand
                | TokenKind::LogicalAnd
        ) || self.member_pointer()?.is_some();
        self.place = start;
        Ok(is_declarator)
    }

    fn pointer_operators(&mut self) -> Result<Vec<(Span, Derivation)>, ParseError> {
        let mut operators = Vec::new();
        while let Some(operator) = self.pointer_operator()? {
            operators.push(operator);
        }
        Ok(operators)
    }

    fn pointer_operator(&mut self) -> Result<Option<(Span, Derivation)>, ParseError> {
        let start = self.span();
        let is_cpp = self.language == HostLanguage::Cpp;
        let derivation = match self.kind() {
            TokenKind::Star => {
                self.advance();
                Derivation::Pointer(self.qualifiers()?)
            }
            TokenKind::Ampersand if is_cpp => {
                self.advance();
                Derivation::Reference { is_rvalue: false }
            }
            TokenKind::LogicalAnd if is_cpp => {
                self.require_cpp11("rvalue reference type")?;
                self.advance();
                Derivation::Reference { is_rvalue: true }
            }
            _ => match self.member_pointer()? {
                Some(class) => Derivation::MemberPointer {
                    class,
                    qualifiers: self.qualifiers()?,
                },
                None => return Ok(None),
            },
        };
        Ok(Some((self.through(start), derivation)))
    }

    /// The class of `C::*`
    fn member_pointer(&mut self) -> Result<Option<QualifiedName>, ParseError> {
        let is_name = self.kind().name().is_some() || self.at(&TokenKind::Scope);
        if self.language != HostLanguage::Cpp || !is_name {
            return Ok(None);
        }
        let start = self.place;
        match self.name() {
            Ok(class) if self.at(&TokenKind::Scope) && *self.next_kind() == TokenKind::Star => {
                self.advance();
                self.advance();
                Ok(Some(class))
            }
            Err(error) if error.kind == ParseErrorKind::NestingLimitExceeded => Err(error),
            _ => {
                self.place = start;
                Ok(None)
            }
        }
    }

    fn array_bound(&mut self) -> Result<CArrayBound, ParseError> {
        if self.at(&TokenKind::RightBracket) {
            return Ok(CArrayBound::Unspecified);
        }
        if self.at(&TokenKind::Star) && *self.next_kind() == TokenKind::RightBracket {
            if !matches!(self.profile, HostLanguageProfile::C(standard) if standard >= CStandard::C99)
            {
                return Err(self.error(ParseErrorKind::NotAvailableInProfile(
                    "variable length array type",
                )));
            }
            self.advance();
            return Ok(CArrayBound::Star);
        }
        let bound: Expr = match self.language {
            HostLanguage::C => self.assignment_expression()?,
            _ => self.constant_expression()?,
        };
        Ok(CArrayBound::Expression(Box::new(bound)))
    }

    fn function(&mut self) -> Result<Derivation, ParseError> {
        let parameters = self.parenthesized(Self::parameters)?;
        if self.language != HostLanguage::Cpp {
            return Ok(Derivation::Function {
                parameters,
                qualifiers: CQualifiers::default(),
                reference: None,
                exceptions: CExceptionSpecification::Unspecified,
            });
        }
        let qualifiers = self.qualifiers()?;
        let reference = match self.kind() {
            TokenKind::Ampersand => Some(CReferenceQualifier::Lvalue),
            TokenKind::LogicalAnd => Some(CReferenceQualifier::Rvalue),
            _ => None,
        };
        if reference.is_some() {
            self.require_cpp11("reference qualifier of a function")?;
            self.advance();
        }
        let exceptions = if !self.at_reserved(Keyword::Noexcept) {
            CExceptionSpecification::Unspecified
        } else {
            self.advance();
            if self.at(&TokenKind::LeftParen) {
                let condition = self.parenthesized(Self::constant_expression)?;
                CExceptionSpecification::NoexceptIf(Box::new(condition))
            } else {
                CExceptionSpecification::Noexcept
            }
        };
        Ok(Derivation::Function {
            parameters,
            qualifiers,
            reference,
            exceptions,
        })
    }

    fn parameters(&mut self) -> Result<CParameters, ParseError> {
        let has_empty_lists = match self.profile {
            HostLanguageProfile::C(standard) => standard >= CStandard::C23,
            _ => true,
        };
        let mut parameters = Vec::new();
        if self.at(&TokenKind::RightParen) {
            return Ok(if has_empty_lists {
                CParameters::List {
                    parameters,
                    is_variadic: false,
                }
            } else {
                CParameters::Unspecified
            });
        }
        if self.at_reserved(Keyword::Void) && *self.next_kind() == TokenKind::RightParen {
            self.advance();
            return Ok(CParameters::List {
                parameters,
                is_variadic: false,
            });
        }
        if self.at(&TokenKind::Ellipsis) && !has_empty_lists {
            return Err(self.error(ParseErrorKind::NotAvailableInProfile(
                "variadic function without a named parameter",
            )));
        }
        loop {
            if self.eat(&TokenKind::Ellipsis) {
                return Ok(CParameters::List {
                    parameters,
                    is_variadic: true,
                });
            }
            let start = self.span();
            let parameter = self.nested(|parser| {
                let base = parser.specified_type()?;
                let (parameter_type, name) =
                    parser.declarator(DeclaredName::Optional)?.apply(base)?;
                Ok(CParameter {
                    parameter_type,
                    name,
                })
            })?;
            if parameter.parameter_type.kind == CTypeKind::Fundamental(FundamentalType::Void) {
                return Err(ParseError {
                    span: self.through(start),
                    kind: ParseErrorKind::InvalidType(TypeError::VoidParameter),
                });
            }
            parameters.push(parameter);
            if !self.eat(&TokenKind::Comma) {
                return Ok(CParameters::List {
                    parameters,
                    is_variadic: false,
                });
            }
        }
    }

    fn has_long_long(&self) -> bool {
        match self.profile {
            HostLanguageProfile::C(standard) => standard >= CStandard::C99,
            HostLanguageProfile::Cpp(standard) => standard >= CppStandard::Cpp11,
            HostLanguageProfile::Fortran(_) => false,
        }
    }

    pub(super) fn require_cpp11(&self, feature: &'static str) -> Result<(), ParseError> {
        match self.profile {
            HostLanguageProfile::Cpp(standard) if standard < CppStandard::Cpp11 => {
                Err(self.error(ParseErrorKind::NotAvailableInProfile(feature)))
            }
            _ => Ok(()),
        }
    }

    fn invalid(&self, error: TypeError) -> ParseError {
        self.error(ParseErrorKind::InvalidType(error))
    }
}

impl FundamentalSpecifiers {
    /// Whether there is at most a sign, as `_BitInt` takes it
    fn is_sign(&self) -> bool {
        self.base.is_none() && self.length == Length::Default && self.domain.is_none()
    }
}

fn conflict(span: Span) -> ParseError {
    ParseError {
        span,
        kind: ParseErrorKind::InvalidType(TypeError::ConflictingSpecifiers),
    }
}

fn type_keyword(keyword: Keyword) -> Option<CTypeKeyword> {
    Some(match keyword {
        Keyword::Struct => CTypeKeyword::Struct,
        Keyword::Union => CTypeKeyword::Union,
        Keyword::Enum => CTypeKeyword::Enum,
        Keyword::Class => CTypeKeyword::Class,
        Keyword::Typename => CTypeKeyword::Typename,
        _ => return None,
    })
}
