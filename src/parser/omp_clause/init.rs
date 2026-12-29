//! Clauses of `interop`, `depobj` and `declare variant` that initialize an
//! object or change the arguments of a variant.

use std::num::NonZeroU64;

use super::{ClauseError, IntegerRange, KnownInteger, ParseError, Parser, known_integer};
use crate::host::{ExprKind, HostLanguage, Literal, ParseErrorKind, StringLiteral, TokenKind};
use crate::ir::{
    AdjustArgsModifier, DepobjUpdateDependence, OmpAppendOperation, OmpClausePayload,
    OmpForeignRuntimeIdentifier, OmpInteropInitModifiers, OmpInteropType, OmpParameterListItem,
    OmpParameterRange, OmpPreferenceSelector, OmpPreferenceSpecification,
};
use crate::keyword::Keyword;

impl Parser<'_> {
    /// `dependence type(locator) : variable`
    pub(super) fn init_depobj(&mut self) -> Result<OmpClausePayload, ParseError> {
        let dependence = self.choice(
            "dependence type",
            &[
                (Keyword::In, DepobjUpdateDependence::In),
                (Keyword::Out, DepobjUpdateDependence::Out),
                (Keyword::Inout, DepobjUpdateDependence::Inout),
                (Keyword::Inoutset, DepobjUpdateDependence::Inoutset),
                (
                    Keyword::Mutexinoutset,
                    DepobjUpdateDependence::Mutexinoutset,
                ),
            ],
        )?;
        let locator = self.parenthesized(Self::locator)?;
        self.expect(&TokenKind::Colon)?;
        Ok(OmpClausePayload::InitDepobj {
            dependence,
            locator,
            variable: self.variable()?,
        })
    }

    /// `modifiers : variable`
    pub(super) fn init_interop(&mut self) -> Result<OmpClausePayload, ParseError> {
        let OmpInteropInitModifiers {
            interop_types,
            preferences,
        } = self.interop_modifiers()?;
        self.expect(&TokenKind::Colon)?;
        Ok(OmpClausePayload::InitInterop {
            interop_types,
            preferences,
            variable: self.variable()?,
        })
    }

    fn interop_modifiers(&mut self) -> Result<OmpInteropInitModifiers, ParseError> {
        let missing = self.invalid_clause(ClauseError::NoInteropType);
        let mut interop_types = Vec::new();
        let mut preferences = None;
        self.list(|parser| {
            if parser.at_call_of(Keyword::PreferType) {
                return parser.set(&mut preferences, |parser| {
                    parser.advance();
                    parser.parenthesized(|parser| parser.list(Self::preference))
                });
            }
            let repeated = parser.invalid_clause(ClauseError::RepeatedModifier);
            let interop_type = parser.choice(
                "`target`, `targetsync` or `prefer_type(…)`",
                &[
                    (Keyword::Target, OmpInteropType::Target),
                    (Keyword::Targetsync, OmpInteropType::Targetsync),
                ],
            )?;
            if interop_types.contains(&interop_type) {
                return Err(repeated);
            }
            interop_types.push(interop_type);
            Ok(())
        })?;
        if interop_types.is_empty() {
            return Err(missing);
        }
        Ok(OmpInteropInitModifiers {
            interop_types,
            preferences: preferences.unwrap_or_default(),
        })
    }

    /// `foreign runtime` or `{fr(…), attr(…), …}`
    fn preference(&mut self) -> Result<OmpPreferenceSpecification, ParseError> {
        if !self.eat(&TokenKind::LeftBrace) {
            return Ok(OmpPreferenceSpecification::ForeignRuntime(
                self.foreign_runtime()?,
            ));
        }
        let mut has_runtime = false;
        let selectors = self.list(|parser| {
            if parser.at_call_of(Keyword::Attr) {
                parser.advance();
                return Ok(OmpPreferenceSelector::Attributes(parser.parenthesized(
                    |parser| parser.list(Self::preference_attribute),
                )?));
            }
            if !parser.at_call_of(Keyword::Fr) {
                return Err(parser.unexpected("`fr(…)` or `attr(…)`"));
            }
            if std::mem::replace(&mut has_runtime, true) {
                return Err(parser.invalid_clause(ClauseError::RepeatedModifier));
            }
            parser.advance();
            Ok(OmpPreferenceSelector::ForeignRuntime(
                parser.parenthesized(Self::foreign_runtime)?,
            ))
        })?;
        self.expect(&TokenKind::RightBrace)?;
        Ok(OmpPreferenceSpecification::Selectors(selectors))
    }

    fn foreign_runtime(&mut self) -> Result<OmpForeignRuntimeIdentifier, ParseError> {
        let value = self.value()?;
        Ok(match &value.ast().kind {
            ExprKind::Literal(Literal::String(name)) => {
                OmpForeignRuntimeIdentifier::StringLiteral(name.clone())
            }
            _ => OmpForeignRuntimeIdentifier::ConstantExpression(value),
        })
    }

    fn preference_attribute(&mut self) -> Result<StringLiteral, ParseError> {
        let error = self.invalid_clause(ClauseError::NotPreferenceAttribute);
        match &self.value()?.ast().kind {
            ExprKind::Literal(Literal::String(attribute))
                if attribute.value.starts_with("ompx_") && !attribute.value.contains(',') =>
            {
                Ok(attribute.clone())
            }
            _ => Err(error),
        }
    }

    /// `interop(modifiers), …`
    pub(super) fn append_args(&mut self) -> Result<OmpClausePayload, ParseError> {
        let operations = self.list(|parser| {
            parser.choice("`interop(…)`", &[(Keyword::Interop, ())])?;
            parser
                .parenthesized(Self::interop_modifiers)
                .map(OmpAppendOperation::Interop)
        })?;
        Ok(OmpClausePayload::AppendArgs { operations })
    }

    /// `operation : list of parameters`
    pub(super) fn adjust_args(&mut self) -> Result<OmpClausePayload, ParseError> {
        // C has no references.
        if self.language() == HostLanguage::C
            && self.kind().keyword() == Some(Keyword::NeedDeviceAddr)
        {
            return Err(self.error(ParseErrorKind::NotAvailableInProfile("`need_device_addr`")));
        }
        let operation = self.choice(
            "`nothing`, `need_device_ptr` or `need_device_addr`",
            &[
                (Keyword::Nothing, AdjustArgsModifier::Nothing),
                (Keyword::NeedDevicePtr, AdjustArgsModifier::NeedDevicePtr),
                (Keyword::NeedDeviceAddr, AdjustArgsModifier::NeedDeviceAddr),
            ],
        )?;
        self.expect(&TokenKind::Colon)?;
        Ok(OmpClausePayload::AdjustArgs {
            operation,
            parameters: self.list(Self::parameter)?,
        })
    }

    /// A name, a position or `first : last`, where one of them can be missing
    fn parameter(&mut self) -> Result<OmpParameterListItem, ParseError> {
        let error = self.unexpected("name, position or range of parameters");
        let not_positive = self.invalid_clause(ClauseError::NotInRange(IntegerRange::Positive));
        let first = if self.at(&TokenKind::Colon) {
            None
        } else {
            Some(self.value()?)
        };
        if self.eat(&TokenKind::Colon) {
            let last = if matches!(self.kind(), TokenKind::Comma | TokenKind::RightParen) {
                None
            } else {
                Some(self.value()?)
            };
            for bound in [&first, &last].into_iter().flatten() {
                if matches!(
                    known_integer(bound.ast()),
                    KnownInteger::OtherType | KnownInteger::Negative | KnownInteger::Value(0)
                ) {
                    return Err(not_positive);
                }
            }
            return OmpParameterRange::new(first, last)
                .map(|range| OmpParameterListItem::Range(Box::new(range)))
                .ok_or(error);
        }
        let first = first.ok_or(error.clone())?;
        match &first.ast().kind {
            ExprKind::Literal(Literal::Integer(position)) => u64::try_from(position.value)
                .ok()
                .and_then(NonZeroU64::new)
                .map(OmpParameterListItem::Position)
                .ok_or(not_positive),
            _ => match first.ast().simple_identifier() {
                Some(name) => Ok(OmpParameterListItem::Named(name.clone())),
                None => Err(error),
            },
        }
    }
}
