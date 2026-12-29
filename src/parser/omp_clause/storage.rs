//! Clauses that name storage: `map`, `to`, `from`, `affinity`, `depend` and
//! `doacross`.

use crate::ast::OmpMapperId;
use crate::host::parser::Parser;
use crate::host::{BinaryOp, ExprKind, HostLanguage, ParseError, Subscript, TokenKind};
use crate::ir::{
    ClauseData, ClauseError, DependIterator, DependType, DoacrossType, IntegerRange, LValue,
    MapModifier, MapRefKind, MapType, MapTypeSpelling, OmpArrayShapingSubscript, OmpDependence,
    OmpDistDataPolicy, OmpDoacrossIteration, OmpDoacrossOffset, OmpDoacrossVectorItem, OmpLocator,
};
use crate::keyword::Keyword;

use super::{KnownInteger, known_integer};

/// What a word in front of the colon of a `map` clause is
#[derive(Debug, Clone, Copy)]
enum MapWord {
    Type(MapType, MapTypeSpelling),
    Modifier(MapModifier),
    Mapper,
}

const MAP_WORDS: &[(Keyword, MapWord)] = {
    use MapTypeSpelling as Spelling;
    &[
        (Keyword::To, MapWord::Type(MapType::To, Spelling::Canonical)),
        (
            Keyword::From,
            MapWord::Type(MapType::From, Spelling::Canonical),
        ),
        (
            Keyword::Tofrom,
            MapWord::Type(MapType::ToFrom, Spelling::Canonical),
        ),
        (
            Keyword::Storage,
            MapWord::Type(MapType::Storage, Spelling::Canonical),
        ),
        (
            Keyword::Alloc,
            MapWord::Type(MapType::Storage, Spelling::Alloc),
        ),
        (
            Keyword::Release,
            MapWord::Type(MapType::Storage, Spelling::Release),
        ),
        (Keyword::Always, MapWord::Modifier(MapModifier::Always)),
        (Keyword::Close, MapWord::Modifier(MapModifier::Close)),
        (Keyword::Present, MapWord::Modifier(MapModifier::Present)),
        (Keyword::SelfWord, MapWord::Modifier(MapModifier::SelfMap)),
        (Keyword::Delete, MapWord::Modifier(MapModifier::Delete)),
        (Keyword::Iterator, MapWord::Modifier(MapModifier::Iterator)),
        (
            Keyword::RefPtee,
            MapWord::Modifier(MapModifier::Ref(MapRefKind::Pointee)),
        ),
        (
            Keyword::RefPtr,
            MapWord::Modifier(MapModifier::Ref(MapRefKind::Pointer)),
        ),
        (
            Keyword::RefPtrPtee,
            MapWord::Modifier(MapModifier::Ref(MapRefKind::PointerAndPointee)),
        ),
        (Keyword::Mapper, MapWord::Mapper),
    ]
};

/// Modifiers of `to` and `from`
#[derive(Debug, Default)]
struct MotionModifiers {
    present: Option<()>,
    mapper: Option<OmpMapperId>,
    iterators: Option<Vec<DependIterator>>,
}

impl Parser<'_> {
    /// `([modifiers and map type :] list)`. The commas between the modifiers
    /// were optional until OpenMP 5.2.
    pub(super) fn map(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            let mut map_type = None;
            let mut modifiers = Vec::new();
            let mut mapper = None;
            let mut iterators = Vec::new();
            if parser.at_modifiers() {
                loop {
                    let repeated = parser.invalid_clause(ClauseError::RepeatedModifier);
                    let second_type = parser.invalid_clause(ClauseError::RepeatedMapType);
                    match parser.choice("map type or modifier", MAP_WORDS)? {
                        MapWord::Type(..) if map_type.is_some() => return Err(second_type),
                        MapWord::Type(kind, spelling) => map_type = Some((kind, spelling)),
                        MapWord::Mapper if mapper.is_some() => return Err(repeated),
                        MapWord::Mapper => mapper = Some(parser.parenthesized(Self::mapper)?),
                        MapWord::Modifier(modifier) => {
                            if modifiers
                                .iter()
                                .any(|other| is_same_modifier(*other, modifier))
                            {
                                return Err(repeated);
                            }
                            if modifier == MapModifier::Iterator {
                                iterators = parser.iterators()?;
                            }
                            modifiers.push(modifier);
                        }
                    }
                    if parser.eat(&TokenKind::Colon) {
                        break;
                    }
                    parser.eat(&TokenKind::Comma);
                }
            }
            if map_type.is_none() && modifiers.contains(&MapModifier::Delete) {
                map_type = Some((MapType::Storage, MapTypeSpelling::Delete));
            }
            let (map_type, map_type_spelling) = match map_type {
                Some((map_type, spelling)) => (Some(map_type), spelling),
                None => (None, MapTypeSpelling::Canonical),
            };
            Ok(ClauseData::Map {
                map_type,
                map_type_spelling,
                modifiers,
                mapper,
                iterators,
                locators: parser.list(Self::locator)?,
            })
        })
    }

    pub(super) fn to(&mut self) -> Result<ClauseData, ParseError> {
        let (modifiers, locators) = self.parenthesized(Self::motion)?;
        Ok(ClauseData::To {
            present: modifiers.present.is_some(),
            mapper: modifiers.mapper,
            iterators: modifiers.iterators.unwrap_or_default(),
            locators,
        })
    }

    pub(super) fn from(&mut self) -> Result<ClauseData, ParseError> {
        let (modifiers, locators) = self.parenthesized(Self::motion)?;
        Ok(ClauseData::From {
            present: modifiers.present.is_some(),
            mapper: modifiers.mapper,
            iterators: modifiers.iterators.unwrap_or_default(),
            locators,
        })
    }

    /// `[present, mapper(…), iterator(…) :] list`
    fn motion(&mut self) -> Result<(MotionModifiers, Vec<OmpLocator>), ParseError> {
        let mut modifiers = MotionModifiers::default();
        if self.at_modifiers() {
            self.list(|parser| match parser.kind().keyword() {
                Some(Keyword::Present) => parser.set(&mut modifiers.present, |parser| {
                    parser.advance();
                    Ok(())
                }),
                Some(Keyword::Mapper) => parser.set(&mut modifiers.mapper, |parser| {
                    parser.advance();
                    parser.parenthesized(Self::mapper)
                }),
                Some(Keyword::Iterator) => parser.set(&mut modifiers.iterators, |parser| {
                    parser.advance();
                    parser.iterators()
                }),
                _ => Err(parser.unexpected("`present`, `mapper(…)` or `iterator(…)`")),
            })?;
            self.expect(&TokenKind::Colon)?;
        }
        Ok((modifiers, self.list(Self::locator)?))
    }

    /// `([iterator(…) :] list)`
    pub(super) fn affinity(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            let mut iterators = Vec::new();
            if parser.at_modifiers() {
                parser.choice("`iterator(…)`", &[(Keyword::Iterator, ())])?;
                iterators = parser.iterators()?;
                parser.expect(&TokenKind::Colon)?;
            }
            Ok(ClauseData::Affinity {
                iterators,
                locators: parser.list(Self::locator)?,
            })
        })
    }

    /// `([iterator(…),] type : list)` or, until OpenMP 5.2, what `doacross` has
    pub(super) fn depend(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            let mut iterators = Vec::new();
            if parser.at_call_of(Keyword::Iterator) {
                parser.advance();
                iterators = parser.iterators()?;
                parser.expect(&TokenKind::Comma)?;
            }
            let dependence = match parser.kind().keyword() {
                Some(Keyword::Source | Keyword::Sink) if iterators.is_empty() => {
                    return parser.doacross_dependence();
                }
                Some(Keyword::Depobj) => {
                    parser.advance();
                    parser.expect(&TokenKind::Colon)?;
                    OmpDependence::Depobjs {
                        objects: parser.list(Self::initialized_depend_object)?,
                    }
                }
                _ => {
                    let kind = parser.choice(
                        "dependence type",
                        &[
                            (Keyword::In, DependType::In),
                            (Keyword::Out, DependType::Out),
                            (Keyword::Inout, DependType::Inout),
                            (Keyword::Inoutset, DependType::Inoutset),
                            (Keyword::Mutexinoutset, DependType::Mutexinoutset),
                        ],
                    )?;
                    parser.expect(&TokenKind::Colon)?;
                    OmpDependence::Locators {
                        kind,
                        locators: parser.list(|parser| parser.depend_locator(kind))?,
                    }
                }
            };
            Ok(ClauseData::Depend {
                dependence,
                iterators,
            })
        })
    }

    fn depend_locator(&mut self, kind: DependType) -> Result<OmpLocator, ParseError> {
        if self.kind().keyword() == Some(Keyword::OmpAllMemory)
            && matches!(kind, DependType::Out | DependType::Inout)
        {
            self.advance();
            return Ok(OmpLocator::AllMemory);
        }
        let error = self.unexpected("lvalue");
        match self.locator()? {
            OmpLocator::FortranCommonBlock(_) => Err(error),
            locator => Ok(locator),
        }
    }

    fn initialized_depend_object(&mut self) -> Result<LValue, ParseError> {
        if self.kind().keyword() == Some(Keyword::OmpAllMemory) {
            return Err(self.invalid_clause(ClauseError::MisplacedAllMemory));
        }
        let error = self.unexpected("depend object");
        let section = self.invalid_clause(ClauseError::SectionOfDependObject);
        let object = LValue::from_expression(self.value()?).map_err(|_| error)?;
        if object.has_array_section() {
            return Err(section);
        }
        Ok(object)
    }

    pub(super) fn doacross(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(Self::doacross_dependence)
    }

    /// `source [: [omp_cur_iteration]]`, `sink : omp_cur_iteration - 1` or
    /// `sink : vector`
    fn doacross_dependence(&mut self) -> Result<ClauseData, ParseError> {
        let kind = self.choice(
            "`source` or `sink`",
            &[
                (Keyword::Source, DoacrossType::Source),
                (Keyword::Sink, DoacrossType::Sink),
            ],
        )?;
        let current = [(Keyword::OmpCurIteration, ())];
        let iteration = match kind {
            DoacrossType::Source => {
                if self.eat(&TokenKind::Colon) && !self.at(&TokenKind::RightParen) {
                    self.choice("`omp_cur_iteration`", &current)?;
                }
                OmpDoacrossIteration::Current
            }
            DoacrossType::Sink => {
                self.expect(&TokenKind::Colon)?;
                if self.kind().keyword() == Some(Keyword::OmpCurIteration) {
                    self.advance();
                    self.expect(&TokenKind::Minus)?;
                    let error = self.unexpected("1");
                    if known_integer(self.value()?.ast()) != KnownInteger::Value(1) {
                        return Err(error);
                    }
                    OmpDoacrossIteration::PreviousCurrent
                } else {
                    OmpDoacrossIteration::Vector(self.list(Self::doacross_item)?)
                }
            }
        };
        Ok(ClauseData::Doacross { kind, iteration })
    }

    /// `variable [+ offset]` or `variable - offset`
    fn doacross_item(&mut self) -> Result<OmpDoacrossVectorItem, ParseError> {
        let error = self.unexpected("loop variable, perhaps with an offset");
        let out_of_range = self.invalid_clause(ClauseError::NotInRange(IntegerRange::NonNegative));
        let expression = self.assignment_expression()?;
        let expression = expression.without_parentheses();
        let (variable, offset) = match &expression.kind {
            ExprKind::Binary {
                op: op @ (BinaryOp::Add | BinaryOp::Subtract),
                left,
                right,
            } => {
                if matches!(
                    known_integer(right),
                    KnownInteger::Negative | KnownInteger::OtherType
                ) {
                    return Err(out_of_range);
                }
                let offset = self.finish((**right).clone());
                let offset = if *op == BinaryOp::Add {
                    OmpDoacrossOffset::Add(offset)
                } else {
                    OmpDoacrossOffset::Subtract(offset)
                };
                (left.without_parentheses(), Some(offset))
            }
            _ => (expression, None),
        };
        let variable = variable.simple_identifier().ok_or(error)?.clone();
        Ok(OmpDoacrossVectorItem { variable, offset })
    }

    /// `(definitions)` behind `iterator`
    fn iterators(&mut self) -> Result<Vec<DependIterator>, ParseError> {
        self.parenthesized(|parser| parser.list(Self::iterator))
    }

    /// Something that denotes storage
    fn locator(&mut self) -> Result<OmpLocator, ParseError> {
        if let Some(name) = self.common_block()? {
            return Ok(OmpLocator::FortranCommonBlock(name));
        }
        if self.kind().keyword() == Some(Keyword::OmpAllMemory) {
            return Err(self.invalid_clause(ClauseError::MisplacedAllMemory));
        }
        if let Some(shaped) = self.shaped_array()? {
            return Ok(shaped);
        }
        let error = self.unexpected("lvalue");
        let base = self.value()?;
        if self.kind().keyword() == Some(Keyword::DistData) {
            self.advance();
            let policy = self.parenthesized(|parser| {
                parser.choice(
                    "`duplicate`",
                    &[(Keyword::Duplicate, OmpDistDataPolicy::Duplicate)],
                )
            })?;
            return Ok(OmpLocator::Distributed { base, policy });
        }
        OmpLocator::try_from(base).map_err(|_| error)
    }

    /// `([n][m])pointer` or, with subscripts, `(([n][m])pointer)[0:n][1]`
    fn shaped_array(&mut self) -> Result<Option<OmpLocator>, ParseError> {
        let mut kinds = self.kinds();
        let is_enclosed = match (kinds.next(), kinds.next(), kinds.next()) {
            _ if self.language() == HostLanguage::Fortran => return Ok(None),
            (Some(TokenKind::LeftParen), Some(TokenKind::LeftBracket), _) => false,
            (
                Some(TokenKind::LeftParen),
                Some(TokenKind::LeftParen),
                Some(TokenKind::LeftBracket),
            ) => true,
            _ => return Ok(None),
        };
        let shape = |parser: &mut Self| {
            let dimensions = parser.parenthesized(|parser| {
                let mut dimensions = vec![parser.bracketed(Self::value)?];
                while parser.at(&TokenKind::LeftBracket) {
                    dimensions.push(parser.bracketed(Self::value)?);
                }
                Ok(dimensions)
            })?;
            let base = parser.cast_expression()?;
            Ok((dimensions, parser.finish(base)))
        };
        let (dimensions, base) = if is_enclosed {
            self.parenthesized(shape)?
        } else {
            shape(self)?
        };
        let mut subscripts = Vec::new();
        while is_enclosed && self.at(&TokenKind::LeftBracket) {
            let subscript = self.bracketed(Self::subscript)?;
            let expression = |value: Box<_>| Box::new(self.finish(*value));
            subscripts.push(match subscript {
                Subscript::Index(index) => OmpArrayShapingSubscript::Index(expression(index)),
                Subscript::Section(section) => OmpArrayShapingSubscript::Section {
                    lower: section.lower.map(expression),
                    length: section.upper_or_length.map(expression),
                    stride: section.stride.map(expression),
                },
            });
        }
        Ok(Some(OmpLocator::ArrayShaping {
            dimensions,
            base,
            subscripts,
        }))
    }
}

fn is_same_modifier(first: MapModifier, second: MapModifier) -> bool {
    first == second || matches!((first, second), (MapModifier::Ref(_), MapModifier::Ref(_)))
}
