//! The clauses that hold directives, and context selectors

use super::super::shared::{Commas, broken_rule};
use super::{ParseError, Parser};
use crate::ast::{
    OmpClauseKind, OmpDirective, OmpDirectiveKind, OmpSelector, OmpSelectorConstruct,
    OmpSelectorDeviceTrait, OmpSelectorEntry, OmpSelectorExtensionCall,
    OmpSelectorExtensionProperty, OmpSelectorExtensionTrait, OmpSelectorImplementationTrait,
    OmpSelectorImplementationTraitKind, OmpSelectorNameListKind, OmpSelectorNameListTrait,
    OmpSelectorRequirement, OmpSelectorTraitSpelling, OmpSelectorTraitValue,
};
use crate::host::{TokenKind, Word};
use crate::ir::{
    ClauseError, Expression, OmpApplyLoopKind, OmpApplyLoopModifier, OmpClausePayload,
    RequireModifier,
};
use crate::keyword::Keyword;

impl Parser<'_> {
    /// `(selector : [directive])`
    pub(super) fn when(&mut self) -> Result<OmpClausePayload, ParseError> {
        let entries = self.context_selector()?;
        self.expect(&TokenKind::Colon)?;
        let directive = if self.at(&TokenKind::RightParen) {
            None
        } else {
            Some(Box::new(self.nested_directive(Commas::Clauses)?))
        };
        Ok(OmpClausePayload::MetadirectiveSelector {
            kind: OmpClauseKind::When,
            selector: Box::new(OmpSelector::new(entries, directive)),
        })
    }

    pub(super) fn match_clause(&mut self) -> Result<OmpClausePayload, ParseError> {
        Ok(OmpClausePayload::MetadirectiveSelector {
            kind: OmpClauseKind::Match,
            selector: Box::new(OmpSelector::new(self.context_selector()?, None)),
        })
    }

    pub(super) fn otherwise(&mut self) -> Result<OmpClausePayload, ParseError> {
        let directive = Box::new(self.nested_directive(Commas::Clauses)?);
        Ok(OmpClausePayload::MetadirectiveSelector {
            kind: OmpClauseKind::Otherwise,
            selector: Box::new(OmpSelector::new(Vec::new(), Some(directive))),
        })
    }

    /// `([loops [(indices)] :] directives)`
    pub(super) fn apply(&mut self) -> Result<OmpClausePayload, ParseError> {
        let loop_modifier = if self.at_modifiers() {
            let kind = self.choice(
                "kind of generated loops",
                &[
                    (Keyword::Fused, OmpApplyLoopKind::Fused),
                    (Keyword::Grid, OmpApplyLoopKind::Grid),
                    (Keyword::Identity, OmpApplyLoopKind::Identity),
                    (Keyword::Interchanged, OmpApplyLoopKind::Interchanged),
                    (Keyword::Intratile, OmpApplyLoopKind::Intratile),
                    (Keyword::Offsets, OmpApplyLoopKind::Offsets),
                    (Keyword::Reversed, OmpApplyLoopKind::Reversed),
                    (Keyword::Split, OmpApplyLoopKind::Split),
                    (Keyword::Unrolled, OmpApplyLoopKind::Unrolled),
                ],
            )?;
            let indices = if self.at(&TokenKind::LeftParen) {
                self.parenthesized(|parser| parser.list(Self::value))?
            } else {
                Vec::new()
            };
            self.expect(&TokenKind::Colon)?;
            Some(OmpApplyLoopModifier { kind, indices })
        } else {
            None
        };
        Ok(OmpClausePayload::Apply {
            loop_modifier,
            applied_directives: self.list(|parser| parser.nested_directive(Commas::Directives))?,
        })
    }

    fn context_selector(&mut self) -> Result<Vec<OmpSelectorEntry>, ParseError> {
        self.traits("set of traits", |parser, set| {
            Ok(Some(match set.keyword() {
                Some(Keyword::Device) => OmpSelectorEntry::Device {
                    traits: parser.trait_set(|parser| parser.device_traits(false))?,
                },
                Some(Keyword::TargetDevice) => OmpSelectorEntry::TargetDevice {
                    traits: parser.trait_set(|parser| parser.device_traits(true))?,
                },
                Some(Keyword::Implementation) => OmpSelectorEntry::Implementation {
                    traits: parser.trait_set(Self::implementation_traits)?,
                },
                Some(Keyword::User) => {
                    let (score, condition) = parser.trait_set(Self::user_condition)?;
                    OmpSelectorEntry::User {
                        score: score.map(Box::new),
                        condition: Box::new(condition),
                    }
                }
                Some(Keyword::Construct) => OmpSelectorEntry::Construct {
                    constructs: parser.trait_set(Self::construct_traits)?,
                },
                _ => return Ok(None),
            }))
        })
    }

    /// `= { traits }`
    fn trait_set<T>(
        &mut self,
        traits: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        self.expect(&TokenKind::Equal)?;
        self.braced(traits)
    }

    /// A list of items that start with different words.  The rule reads what
    /// follows the word, or finds nothing if the word is not `expected`.
    fn traits<T>(
        &mut self,
        expected: &'static str,
        mut rule: impl FnMut(&mut Self, &Word) -> Result<Option<T>, ParseError>,
    ) -> Result<Vec<T>, ParseError> {
        let mut names = Vec::new();
        self.list(|parser| {
            let unexpected = parser.unexpected(expected);
            let Some(name) = parser.word() else {
                return Err(unexpected);
            };
            if names.contains(&name) {
                return Err(parser.invalid_clause(ClauseError::RepeatedTrait));
            }
            names.push(name);
            parser.advance();
            rule(parser, name)?.ok_or(unexpected)
        })
    }

    fn device_traits(
        &mut self,
        is_target_device: bool,
    ) -> Result<Vec<OmpSelectorDeviceTrait>, ParseError> {
        use OmpSelectorNameListKind as Names;

        self.traits("trait of a device", |parser, name| {
            Ok(Some(match name.keyword() {
                Some(Keyword::Kind) => {
                    OmpSelectorDeviceTrait::NameList(parser.name_list(Names::Kind)?)
                }
                Some(Keyword::Isa) => {
                    OmpSelectorDeviceTrait::NameList(parser.name_list(Names::Isa)?)
                }
                Some(Keyword::Arch) => {
                    OmpSelectorDeviceTrait::NameList(parser.name_list(Names::Arch)?)
                }
                Some(Keyword::DeviceNum | Keyword::Uid) if !is_target_device => return Ok(None),
                Some(Keyword::DeviceNum) => {
                    OmpSelectorDeviceTrait::DeviceNum(parser.parenthesized(Self::value)?)
                }
                Some(Keyword::Uid) => {
                    OmpSelectorDeviceTrait::Uid(parser.parenthesized(Self::trait_name)?.into())
                }
                _ => OmpSelectorDeviceTrait::Extension(OmpSelectorExtensionTrait::new(
                    name.identifier().clone(),
                    parser.extension_properties()?,
                )),
            }))
        })
    }

    fn implementation_traits(&mut self) -> Result<Vec<OmpSelectorImplementationTrait>, ParseError> {
        use OmpSelectorImplementationTraitKind as Trait;
        use OmpSelectorNameListKind as Names;

        self.traits("trait of the implementation", |parser, name| {
            let requirement = |requirement| {
                Some(OmpSelectorImplementationTrait::new(
                    None,
                    Trait::Requirement(requirement),
                ))
            };
            let keyword = match name.keyword() {
                // Clauses of `requires` were traits before OpenMP 5.1.
                Some(Keyword::ReverseOffload) => {
                    return Ok(requirement(RequireModifier::ReverseOffload));
                }
                Some(Keyword::UnifiedAddress) => {
                    return Ok(requirement(RequireModifier::UnifiedAddress));
                }
                Some(Keyword::UnifiedSharedMemory) => {
                    return Ok(requirement(RequireModifier::UnifiedSharedMemory));
                }
                Some(Keyword::DynamicAllocators) => {
                    return Ok(requirement(RequireModifier::DynamicAllocators));
                }
                Some(Keyword::SelfMaps) => {
                    return Ok(requirement(RequireModifier::SelfMaps));
                }
                Some(Keyword::DeviceSafesync) => {
                    return Ok(requirement(RequireModifier::DeviceSafesync));
                }
                keyword => keyword,
            };
            let extension = |properties| {
                Trait::Extension(OmpSelectorExtensionTrait::new(
                    name.identifier().clone(),
                    properties,
                ))
            };
            let can_be_bare = !matches!(
                keyword,
                Some(
                    Keyword::Vendor
                        | Keyword::Extension
                        | Keyword::AtomicDefaultMemOrder
                        | Keyword::Requires
                )
            );
            if can_be_bare && !parser.at(&TokenKind::LeftParen) {
                return Ok(Some(OmpSelectorImplementationTrait::new(
                    None,
                    extension(Vec::new()),
                )));
            }
            let (score, kind) = parser.parenthesized(|parser| {
                let score = parser.score()?;
                let kind = match keyword {
                    Some(Keyword::Vendor) => Trait::NameList(parser.names_of(Names::Vendor)?),
                    Some(Keyword::Extension) => Trait::NameList(parser.names_of(Names::Extension)?),
                    Some(Keyword::AtomicDefaultMemOrder) => {
                        Trait::AtomicDefaultMemOrder(parser.memory_order_name()?)
                    }
                    Some(Keyword::Requires) => Trait::Requires(parser.requirements()?),
                    _ => extension(parser.distinct(Self::extension_property)?),
                };
                Ok((score, kind))
            })?;
            Ok(Some(OmpSelectorImplementationTrait::new(score, kind)))
        })
    }

    /// Clauses of `requires` with commas between them
    fn requirements(&mut self) -> Result<Vec<OmpSelectorRequirement>, ParseError> {
        self.traits("clause of `requires`", |parser, name| {
            let requirement = match name.keyword() {
                Some(Keyword::AtomicDefaultMemOrder) => {
                    let order = parser.parenthesized(Self::memory_order_name)?;
                    return Ok(Some(OmpSelectorRequirement::new(
                        RequireModifier::AtomicDefaultMemOrder(order),
                        None,
                    )));
                }
                Some(Keyword::ReverseOffload) => RequireModifier::ReverseOffload,
                Some(Keyword::UnifiedAddress) => RequireModifier::UnifiedAddress,
                Some(Keyword::UnifiedSharedMemory) => RequireModifier::UnifiedSharedMemory,
                Some(Keyword::DynamicAllocators) => RequireModifier::DynamicAllocators,
                Some(Keyword::SelfMaps) => RequireModifier::SelfMaps,
                Some(Keyword::DeviceSafesync) => RequireModifier::DeviceSafesync,
                _ => match name.implementation_defined_requirement() {
                    Some(name) => {
                        return Ok(Some(OmpSelectorRequirement::new(
                            RequireModifier::ImplementationDefined(name),
                            None,
                        )));
                    }
                    None => return Ok(None),
                },
            };
            let required = if parser.at(&TokenKind::LeftParen) {
                Some(parser.parenthesized(Self::value)?)
            } else {
                None
            };
            Ok(Some(OmpSelectorRequirement::new(requirement, required)))
        })
    }

    /// `condition([score(value) :] condition)`
    fn user_condition(&mut self) -> Result<(Option<Expression>, Expression), ParseError> {
        self.choice("`condition`", &[(Keyword::Condition, ())])?;
        self.parenthesized(|parser| Ok((parser.score()?, parser.value()?)))
    }

    fn construct_traits(&mut self) -> Result<Vec<OmpSelectorConstruct>, ParseError> {
        let mut kinds = Vec::new();
        self.list(|parser| {
            let repeated = parser.invalid_clause(ClauseError::RepeatedTrait);
            let construct = parser.construct_trait()?;
            let kind = construct.kind();
            if kinds.contains(&kind) {
                return Err(repeated);
            }
            kinds.push(kind);
            Ok(OmpSelectorConstruct::new(construct))
        })
    }

    /// The name of a construct.  Only `simd` has properties: the clauses of
    /// `declare simd`.
    fn construct_trait(&mut self) -> Result<OmpDirective, ParseError> {
        let start = self.span();
        let (kind, alias) = self.omp_directive_name()?;
        let span = self.through(start);
        let clauses = if kind == OmpDirectiveKind::Simd && self.at(&TokenKind::LeftParen) {
            self.parenthesized(|parser| {
                let missing = parser.unexpected("clause");
                let clauses = parser.clauses(Commas::Clauses, |parser, separator| {
                    parser.omp_clause(OmpDirectiveKind::DeclareSimd, separator)
                })?;
                if clauses.is_empty() {
                    Err(missing)
                } else {
                    Ok(clauses)
                }
            })?
        } else {
            Vec::new()
        };
        OmpDirective::new(kind, None, clauses, alias, span)
            .map_err(|error| broken_rule(span, error))
    }

    /// `score(value) :`
    fn score(&mut self) -> Result<Option<Expression>, ParseError> {
        if !self.at_call_of(Keyword::Score) {
            return Ok(None);
        }
        self.advance();
        let score = self.parenthesized(Self::value)?;
        self.expect(&TokenKind::Colon)?;
        Ok(Some(score))
    }

    fn name_list(
        &mut self,
        kind: OmpSelectorNameListKind,
    ) -> Result<OmpSelectorNameListTrait, ParseError> {
        self.parenthesized(|parser| parser.names_of(kind))
    }

    /// The names of a trait.  `gnu` and `"gnu"` are the same one.
    fn names_of(
        &mut self,
        kind: OmpSelectorNameListKind,
    ) -> Result<OmpSelectorNameListTrait, ParseError> {
        let mut names = Vec::new();
        let properties = self.list(|parser| {
            let repeated = parser.invalid_clause(ClauseError::RepeatedProperty);
            let spelling = parser.trait_name()?;
            let name = spelling.name().to_owned();
            if names.contains(&name) {
                return Err(repeated);
            }
            names.push(name);
            Ok(match kind {
                OmpSelectorNameListKind::Kind => OmpSelectorTraitValue::of_device_kind(spelling),
                OmpSelectorNameListKind::Vendor => OmpSelectorTraitValue::of_vendor(spelling),
                OmpSelectorNameListKind::Isa
                | OmpSelectorNameListKind::Arch
                | OmpSelectorNameListKind::Extension => spelling.into(),
            })
        })?;
        Ok(OmpSelectorNameListTrait::new(kind, properties))
    }

    /// An identifier or a string
    fn trait_name(&mut self) -> Result<OmpSelectorTraitSpelling, ParseError> {
        if let TokenKind::String(name) = self.kind() {
            self.advance();
            return Ok(OmpSelectorTraitSpelling::StringLiteral(name.clone()));
        }
        Ok(OmpSelectorTraitSpelling::Identifier(
            self.identifier("identifier or string")?,
        ))
    }

    fn extension_properties(&mut self) -> Result<Vec<OmpSelectorExtensionProperty>, ParseError> {
        if self.at(&TokenKind::LeftParen) {
            self.parenthesized(|parser| parser.distinct(Self::extension_property))
        } else {
            Ok(Vec::new())
        }
    }

    /// A list without repeated items
    fn distinct<T: PartialEq>(
        &mut self,
        mut rule: impl FnMut(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Vec<T>, ParseError> {
        let mut items = Vec::new();
        loop {
            let repeated = self.invalid_clause(ClauseError::RepeatedProperty);
            let item = rule(self)?;
            if items.contains(&item) {
                return Err(repeated);
            }
            items.push(item);
            if !self.eat(&TokenKind::Comma) {
                return Ok(items);
            }
        }
    }

    /// A name, a name with further properties, or a constant
    fn extension_property(&mut self) -> Result<OmpSelectorExtensionProperty, ParseError> {
        let is_whole = matches!(self.next_kind(), TokenKind::Comma | TokenKind::RightParen);
        match self.kind() {
            TokenKind::String(_) => Ok(OmpSelectorExtensionProperty::Name(
                self.trait_name()?.into(),
            )),
            kind if kind.name().is_some() && is_whole => Ok(OmpSelectorExtensionProperty::Name(
                self.trait_name()?.into(),
            )),
            kind if kind.name().is_some() && *self.next_kind() == TokenKind::LeftParen => self
                .nested_structure(|parser| {
                    let start = parser.span();
                    let name = parser.identifier("name of a property")?;
                    let properties = parser.extension_properties()?;
                    let call =
                        OmpSelectorExtensionCall::new(name, properties, parser.through(start));
                    Ok(OmpSelectorExtensionProperty::Call(call))
                }),
            _ => Ok(OmpSelectorExtensionProperty::ConstantInteger(self.value()?)),
        }
    }
}
