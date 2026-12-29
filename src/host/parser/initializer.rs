//! Initializers in braces.

use super::{ParseError, ParseErrorKind, Parser};
use crate::host::ast::{
    Designator, HostLanguage, Initializer, InitializerElement, InitializerList,
};
use crate::host::lexer::TokenKind;
use crate::version::{CStandard, CppStandard, HostLanguageProfile};

impl Parser<'_> {
    pub(crate) fn initializer(&mut self) -> Result<Initializer, ParseError> {
        Ok(if self.at(&TokenKind::LeftBrace) {
            Initializer::List(self.initializer_list()?)
        } else {
            Initializer::Expression(Box::new(self.assignment_expression()?))
        })
    }

    pub(crate) fn initializer_list(&mut self) -> Result<InitializerList, ParseError> {
        let elements = self.nested(|parser| {
            parser.enclosed(
                &TokenKind::LeftBrace,
                Self::initializer_elements,
                &TokenKind::RightBrace,
            )
        })?;
        Ok(InitializerList { elements })
    }

    /// The last element can have a comma behind it.
    fn initializer_elements(&mut self) -> Result<Vec<InitializerElement>, ParseError> {
        let mut elements = Vec::new();
        while !self.at(&TokenKind::RightBrace) {
            elements.push(self.initializer_element()?);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        Ok(elements)
    }

    fn initializer_element(&mut self) -> Result<InitializerElement, ParseError> {
        let designators = self.designators()?;
        let has_only_braces = self.language == HostLanguage::Cpp && self.at(&TokenKind::LeftBrace);
        if !designators.is_empty() && !has_only_braces {
            self.expect(&TokenKind::Equal)?;
        }
        Ok(InitializerElement {
            designators,
            value: self.initializer()?,
        })
    }

    fn designators(&mut self) -> Result<Vec<Designator>, ParseError> {
        let mut designators = Vec::new();
        loop {
            let designator = if self.at(&TokenKind::Dot) {
                self.require_c_family(
                    CStandard::C99,
                    CppStandard::Cpp20,
                    "designated initializer",
                )?;
                self.advance();
                Designator::Member(self.identifier("name of a member")?)
            } else if self.language == HostLanguage::C && self.at(&TokenKind::LeftBracket) {
                self.require_c_family(
                    CStandard::C99,
                    CppStandard::Cpp20,
                    "designated initializer",
                )?;
                Designator::Index(Box::new(self.bracketed(Self::constant_expression)?))
            } else {
                return Ok(designators);
            };
            designators.push(designator);
        }
    }

    /// Fails if the feature came with a later standard of C or C++.
    pub(super) fn require_c_family(
        &self,
        first_c: CStandard,
        first_cpp: CppStandard,
        feature: &'static str,
    ) -> Result<(), ParseError> {
        let is_available = match self.profile {
            HostLanguageProfile::C(standard) => standard >= first_c,
            HostLanguageProfile::Cpp(standard) => standard >= first_cpp,
            HostLanguageProfile::Fortran(_) => false,
        };
        if is_available {
            Ok(())
        } else {
            Err(self.error(ParseErrorKind::NotAvailableInProfile(feature)))
        }
    }
}
