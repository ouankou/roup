//! Types of Fortran.

use super::{ParseError, ParseErrorKind, Parser};
use crate::host::ast::{Expr, IntegerSuffix};
use crate::host::lexer::TokenKind;
use crate::host::types::{
    FortranCharacterLength, FortranKindSelector, FortranNumericType, FortranType,
    FortranTypeParameter, FortranTypeParameterValue, FortranTypeSpecifier,
};
use crate::keyword::Keyword;
use crate::version::{FortranStandard, HostLanguage, HostLanguageProfile};

impl Parser<'_> {
    pub(super) fn fortran_type(&mut self) -> Result<FortranType, ParseError> {
        let keyword = self.kind().keyword();
        if let Some(intrinsic) = keyword.and_then(intrinsic_type) {
            self.advance();
            return self.intrinsic_type(intrinsic);
        }
        match keyword {
            Some(Keyword::Type) => {
                self.require_fortran(FortranStandard::Fortran90, "Fortran derived type")?;
                self.advance();
                self.parenthesized(Self::declared_type)
            }
            Some(Keyword::Class) => {
                self.require_fortran(
                    FortranStandard::Fortran2003,
                    "Fortran polymorphic class type",
                )?;
                self.advance();
                self.parenthesized(|parser| {
                    if parser.eat(&TokenKind::Star) {
                        Ok(FortranType::UnlimitedPolymorphic)
                    } else {
                        parser.derived_type(FortranTypeSpecifier::Class)
                    }
                })
            }
            _ => self.derived_type(FortranTypeSpecifier::Bare),
        }
    }

    /// The operand of `type`
    fn declared_type(&mut self) -> Result<FortranType, ParseError> {
        if self.at(&TokenKind::Star) {
            self.require_fortran(FortranStandard::Fortran2018, "Fortran assumed type")?;
            self.advance();
            return Ok(FortranType::Assumed);
        }
        match self.kind().keyword().and_then(intrinsic_type) {
            Some(intrinsic) => {
                self.require_fortran(FortranStandard::Fortran2008, "intrinsic type in `type`")?;
                self.advance();
                self.intrinsic_type(intrinsic)
            }
            None => self.derived_type(FortranTypeSpecifier::Type),
        }
    }

    fn derived_type(&mut self, specifier: FortranTypeSpecifier) -> Result<FortranType, ParseError> {
        let name = self.identifier("type name")?;
        let parameters = if self.at(&TokenKind::LeftParen) {
            self.require_fortran(FortranStandard::Fortran2003, "Fortran type parameter")?;
            self.parenthesized(|parser| parser.list(Self::type_parameter))?
        } else {
            Vec::new()
        };
        Ok(FortranType::Derived {
            specifier,
            name,
            parameters,
        })
    }

    fn intrinsic_type(&mut self, intrinsic: IntrinsicType) -> Result<FortranType, ParseError> {
        Ok(match intrinsic {
            IntrinsicType::Numeric(base) => FortranType::Numeric {
                base,
                kind: self.kind_selector()?,
            },
            IntrinsicType::Double => {
                let kind = match self.kind().keyword() {
                    Some(Keyword::Precision) => FortranType::DoublePrecision,
                    Some(Keyword::Complex) => FortranType::DoubleComplex,
                    _ => return Err(self.unexpected("`precision` or `complex`")),
                };
                self.advance();
                kind
            }
            IntrinsicType::DoublePrecision => FortranType::DoublePrecision,
            IntrinsicType::DoubleComplex => FortranType::DoubleComplex,
            IntrinsicType::Character => self.character_type()?,
        })
    }

    fn kind_selector(&mut self) -> Result<FortranKindSelector, ParseError> {
        if self.eat(&TokenKind::Star) {
            let bytes = match self.kind() {
                TokenKind::Integer(literal) if literal.suffix == IntegerSuffix::None => {
                    u32::try_from(literal.value).ok()
                }
                _ => None,
            };
            let Some(bytes) = bytes else {
                return Err(self.unexpected("number of bytes"));
            };
            self.advance();
            return Ok(FortranKindSelector::Bytes(bytes));
        }
        if !self.at(&TokenKind::LeftParen) {
            return Ok(FortranKindSelector::Default);
        }
        self.require_fortran(FortranStandard::Fortran90, "Fortran kind selector")?;
        self.parenthesized(|parser| {
            parser.eat_argument_keyword(Keyword::Kind);
            Ok(FortranKindSelector::Kind(Box::new(parser.expression()?)))
        })
    }

    fn character_type(&mut self) -> Result<FortranType, ParseError> {
        if self.eat(&TokenKind::Star) {
            let length = if self.at(&TokenKind::LeftParen) {
                self.parenthesized(Self::type_parameter_value)?
            } else if matches!(self.kind(), TokenKind::Integer(_)) {
                FortranTypeParameterValue::Expression(Box::new(self.literal()?))
            } else {
                return Err(self.unexpected("length of a character"));
            };
            return Ok(FortranType::Character {
                length: FortranCharacterLength::Star(length),
                kind: None,
            });
        }
        let mut length = FortranCharacterLength::Default;
        let mut kind: Option<Box<Expr>> = None;
        if self.at(&TokenKind::LeftParen) {
            self.require_fortran(FortranStandard::Fortran90, "Fortran length selector")?;
            self.parenthesized(|parser| {
                let has_kind_first = parser.eat_argument_keyword(Keyword::Kind);
                if has_kind_first {
                    kind = Some(Box::new(parser.expression()?));
                } else {
                    parser.eat_argument_keyword(Keyword::Len);
                    length = FortranCharacterLength::Selector(parser.type_parameter_value()?);
                }
                if !parser.eat(&TokenKind::Comma) {
                    return Ok(());
                }
                if has_kind_first {
                    if !parser.eat_argument_keyword(Keyword::Len) {
                        return Err(parser.unexpected("`len=`"));
                    }
                    length = FortranCharacterLength::Selector(parser.type_parameter_value()?);
                } else {
                    parser.eat_argument_keyword(Keyword::Kind);
                    kind = Some(Box::new(parser.expression()?));
                }
                Ok(())
            })?;
        }
        Ok(FortranType::Character { length, kind })
    }

    fn type_parameter(&mut self) -> Result<FortranTypeParameter, ParseError> {
        let name = if *self.next_kind() == TokenKind::Equal {
            let name = self.identifier("name of a type parameter")?;
            self.advance();
            Some(name)
        } else {
            None
        };
        Ok(FortranTypeParameter {
            name,
            value: self.type_parameter_value()?,
        })
    }

    fn type_parameter_value(&mut self) -> Result<FortranTypeParameterValue, ParseError> {
        Ok(if self.eat(&TokenKind::Star) {
            FortranTypeParameterValue::Assumed
        } else if self.eat(&TokenKind::Colon) {
            self.require_fortran(FortranStandard::Fortran2003, "Fortran deferred length")?;
            FortranTypeParameterValue::Deferred
        } else {
            FortranTypeParameterValue::Expression(Box::new(self.expression()?))
        })
    }

    /// Consumes `keyword =`.
    fn eat_argument_keyword(&mut self, keyword: Keyword) -> bool {
        let found = self.kind().keyword() == Some(keyword) && *self.next_kind() == TokenKind::Equal;
        if found {
            self.advance();
            self.advance();
        }
        found
    }

    /// The `::` between a type and what it declares. The lexer leaves it as
    /// two tokens because an array section can have such ones, too.
    pub(super) fn double_colon(&mut self) -> Result<(), ParseError> {
        if !self.is_double_colon(self.place.cursor) {
            return Err(self.unexpected("`::`"));
        }
        self.expect(&TokenKind::Colon)?;
        self.expect(&TokenKind::Colon)
    }

    /// Whether the two colons that Fortran writes in declarations start at the
    /// token. The lexer cannot join them, since `a(::2)` is a section.
    pub(super) fn is_double_colon(&self, cursor: usize) -> bool {
        self.language == HostLanguage::Fortran
            && matches!(
                self.tokens.get(cursor..cursor + 2),
                Some([first, second])
                    if first.kind == TokenKind::Colon
                        && second.kind == TokenKind::Colon
                        && first.span.end_byte() == second.span.start_byte()
            )
    }

    pub(super) fn require_fortran(
        &self,
        first: FortranStandard,
        feature: &'static str,
    ) -> Result<(), ParseError> {
        match self.profile {
            HostLanguageProfile::Fortran(standard) if standard < first => {
                Err(self.error(ParseErrorKind::NotAvailableInProfile(feature)))
            }
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Copy)]
enum IntrinsicType {
    Numeric(FortranNumericType),
    /// The first word of `double precision` or `double complex`
    Double,
    DoublePrecision,
    DoubleComplex,
    Character,
}

fn intrinsic_type(keyword: Keyword) -> Option<IntrinsicType> {
    Some(match keyword {
        Keyword::Integer => IntrinsicType::Numeric(FortranNumericType::Integer),
        Keyword::Real => IntrinsicType::Numeric(FortranNumericType::Real),
        Keyword::Complex => IntrinsicType::Numeric(FortranNumericType::Complex),
        Keyword::Logical => IntrinsicType::Numeric(FortranNumericType::Logical),
        Keyword::Double => IntrinsicType::Double,
        Keyword::DoublePrecision => IntrinsicType::DoublePrecision,
        Keyword::DoubleComplex => IntrinsicType::DoubleComplex,
        Keyword::Character => IntrinsicType::Character,
        _ => return None,
    })
}
