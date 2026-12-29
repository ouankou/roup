//! The arguments of OpenMP clauses.

use crate::ast::{OmpClauseKind, OmpDirectiveKind};
use crate::host::parser::{Parser, parse_all};
use crate::host::{
    Expr, ExprKind, HostLanguage, Literal, ParseError, ParseErrorKind, TokenKind, UnaryOp,
};
use crate::ir::{
    AllocateSourceSyntax, AtKind, AtomicOp, BindModifier, ClauseData, ClauseError, ClauseItem,
    DefaultKind, DefaultmapBehavior, DefaultmapCategory, DepobjUpdateDependence, DeviceModifier,
    DeviceType, Expression, ExtendedAtomicKind, FirstprivateModifier, GrainsizeModifier,
    IntegerRange, LastprivateModifier, LinearModifier, LinearSourceSyntax, MemoryOrder,
    MemscopeKind, NumTasksModifier, OmpCount, OrderKind, OrderModifier, ParserConfig, ProcBind,
    RequireModifier, ScanClauseMode, ScheduleKind, ScheduleModifier, SeverityKind, ThreadsetKind,
    Variable,
};
use crate::keyword::Keyword;

use super::clause::ClauseKind;

mod storage;

/// The data of a clause, or nothing if [`super::semantic`] still reads it.
pub(super) fn parse_clause_argument(
    kind: OmpClauseKind,
    directive: OmpDirectiveKind,
    argument: &ClauseKind<'_>,
    config: &ParserConfig,
) -> Result<Option<ClauseData>, ParseError> {
    let source = match argument {
        ClauseKind::Bare => String::new(),
        ClauseKind::Parenthesized(argument) => format!("({argument})"),
        ClauseKind::FlushMemoryOrderArgument(_) | ClauseKind::ReductionClause { .. } => {
            return Ok(None);
        }
    };
    parse_all(&source, config.profile(), |parser| {
        let data = parser.omp_clause(kind, directive)?;
        while data.is_none() && !parser.at(&TokenKind::End) {
            parser.advance();
        }
        Ok(data)
    })
}

impl Parser<'_> {
    /// What follows the name of a clause
    fn omp_clause(
        &mut self,
        kind: OmpClauseKind,
        directive: OmpDirectiveKind,
    ) -> Result<Option<ClauseData>, ParseError> {
        use OmpClauseKind as Kind;

        Ok(Some(match kind {
            Kind::Nowait => ClauseData::Nowait {
                do_not_synchronize: self.optional(Self::value)?,
            },
            Kind::Nogroup => ClauseData::Nogroup {
                do_not_synchronize: self.optional(Self::value)?,
            },
            Kind::Untied => ClauseData::Untied {
                can_change_threads: self.optional(Self::value)?,
            },
            Kind::Mergeable => ClauseData::Mergeable {
                can_merge: self.optional(Self::value)?,
            },
            Kind::Full => ClauseData::Full {
                fully_unroll: self.optional(Self::value)?,
            },
            Kind::Partial => ClauseData::Partial {
                unroll_factor: self.optional(Self::value)?,
            },
            Kind::Threads => ClauseData::Threads {
                apply_to_threads: self.optional(Self::value)?,
            },
            Kind::Simd => ClauseData::Simd {
                apply_to_simd: self.optional(Self::value)?,
            },
            Kind::InitComplete => ClauseData::InitComplete {
                create_init_phase: self.optional(Self::value)?,
            },
            Kind::Replayable => ClauseData::Replayable {
                replayable_expression: self.optional(Self::value)?,
            },
            Kind::Indirect => ClauseData::Indirect {
                invoked_by_fptr: self.optional(Self::value)?,
            },
            Kind::Safesync => ClauseData::Safesync {
                width: self.optional(Self::value)?,
            },
            Kind::Transparent => ClauseData::Transparent {
                impex_type: self.optional(Self::value)?,
            },
            Kind::GraphReset => ClauseData::GraphReset {
                condition: self.optional(Self::value)?,
            },
            Kind::Ordered => ClauseData::Ordered {
                n: self.optional(Self::value)?,
            },
            Kind::Inbranch | Kind::Notinbranch => ClauseData::Branch {
                kind,
                condition: self.optional(Self::value)?,
            },
            Kind::NoOpenmp
            | Kind::NoOpenmpConstructs
            | Kind::NoOpenmpRoutines
            | Kind::NoParallelism => ClauseData::Assumption {
                kind,
                can_assume: self.optional(Self::value)?,
            },

            Kind::SeqCst => self.memory_order(MemoryOrder::SeqCst)?,
            Kind::AcqRel => self.memory_order(MemoryOrder::AcqRel)?,
            Kind::Release => self.memory_order(MemoryOrder::Release)?,
            Kind::Acquire => self.memory_order(MemoryOrder::Acquire)?,
            Kind::Relaxed => self.memory_order(MemoryOrder::Relaxed)?,
            Kind::Read => self.atomic_operation(AtomicOp::Read)?,
            Kind::Write => self.atomic_operation(AtomicOp::Write)?,
            Kind::Update => self.atomic_operation(AtomicOp::Update)?,
            Kind::Capture => self.extended_atomic(ExtendedAtomicKind::Capture)?,
            Kind::Compare => self.extended_atomic(ExtendedAtomicKind::Compare)?,
            Kind::Weak => self.extended_atomic(ExtendedAtomicKind::Weak)?,

            Kind::ReverseOffload => self.requirement(RequireModifier::ReverseOffload)?,
            Kind::UnifiedAddress => self.requirement(RequireModifier::UnifiedAddress)?,
            Kind::UnifiedSharedMemory => self.requirement(RequireModifier::UnifiedSharedMemory)?,
            Kind::DynamicAllocators => self.requirement(RequireModifier::DynamicAllocators)?,
            Kind::SelfMaps => self.requirement(RequireModifier::SelfMaps)?,
            Kind::DeviceSafesync => self.requirement(RequireModifier::DeviceSafesync)?,

            Kind::If => ClauseData::If {
                condition: self.parenthesized(Self::value)?,
            },
            Kind::Final => ClauseData::Final {
                condition: self.parenthesized(Self::value)?,
            },
            Kind::Holds => ClauseData::Holds {
                condition: self.parenthesized(Self::value)?,
            },
            Kind::Nocontext => ClauseData::Nocontext {
                condition: self.parenthesized(Self::value)?,
            },
            Kind::Novariants => ClauseData::Novariants {
                condition: self.parenthesized(Self::value)?,
            },
            Kind::Collapse => ClauseData::Collapse {
                n: self.parenthesized(Self::value)?,
            },
            Kind::ThreadLimit => ClauseData::ThreadLimit {
                limit: self.parenthesized(Self::value)?,
            },
            Kind::Safelen => ClauseData::Safelen {
                length: self.parenthesized(Self::value)?,
            },
            Kind::Simdlen => ClauseData::Simdlen {
                length: self.parenthesized(Self::value)?,
            },
            Kind::Filter => ClauseData::Filter {
                thread_num: self.parenthesized(Self::value)?,
            },
            Kind::Priority => ClauseData::Priority {
                priority: self.parenthesized(Self::value)?,
            },
            Kind::Hint => ClauseData::Hint {
                value: self.parenthesized(Self::value)?,
            },
            Kind::Allocator => ClauseData::Allocator {
                allocator: self.parenthesized(Self::value)?,
            },
            Kind::Collector => ClauseData::Collector {
                expression: self.parenthesized(Self::value)?,
            },
            Kind::Inductor => ClauseData::Inductor {
                expression: self.parenthesized(Self::inductor)?,
            },
            Kind::Align => ClauseData::Align {
                alignment: self.parenthesized(|parser| parser.integer(IntegerRange::PowerOfTwo))?,
            },
            Kind::GraphId => ClauseData::GraphId {
                value: self.parenthesized(|parser| parser.integer(IntegerRange::All))?,
            },
            Kind::Message => ClauseData::Message {
                value: self.parenthesized(Self::text)?,
            },
            Kind::Looprange => {
                let (first, count) = self.parenthesized(|parser| {
                    let first = parser.value()?;
                    parser.expect(&TokenKind::Comma)?;
                    Ok((first, parser.value()?))
                })?;
                ClauseData::Looprange { first, count }
            }
            Kind::Sizes => ClauseData::Sizes {
                sizes: self.parenthesized(|parser| {
                    parser.list(|parser| parser.integer(IntegerRange::Positive))
                })?,
            },
            Kind::Permutation => ClauseData::Permutation {
                positions: self.permutation()?,
            },
            Kind::Counts => ClauseData::Counts {
                counts: self.counts()?,
            },

            Kind::Private => ClauseData::Private {
                items: self.variables()?,
            },
            Kind::Shared => ClauseData::Shared {
                items: self.variables()?,
            },
            Kind::CopyIn => ClauseData::Copyin {
                items: self.variables()?,
            },
            Kind::Copyprivate => ClauseData::Copyprivate {
                items: self.variables()?,
            },
            Kind::UseDevicePtr => ClauseData::UseDevicePtr {
                items: self.variables()?,
            },
            Kind::UseDeviceAddr => ClauseData::UseDeviceAddr {
                items: self.variables()?,
            },
            Kind::IsDevicePtr => ClauseData::IsDevicePtr {
                items: self.variables()?,
            },
            Kind::HasDeviceAddr => ClauseData::HasDeviceAddr {
                items: self.variables()?,
            },
            Kind::Link | Kind::Interop | Kind::Local | Kind::Nontemporal => ClauseData::ItemList {
                kind,
                items: self.variables()?,
            },
            Kind::Uniform => ClauseData::Uniform {
                parameters: self.parenthesized(|parser| {
                    parser.list(|parser| {
                        Ok(ClauseItem::Identifier(
                            parser.identifier("name of a parameter")?,
                        ))
                    })
                })?,
            },
            Kind::Inclusive => ClauseData::Scan {
                mode: ScanClauseMode::Inclusive,
                items: self.variables()?,
            },
            Kind::Exclusive => ClauseData::Scan {
                mode: ScanClauseMode::Exclusive,
                items: self.variables()?,
            },
            Kind::Enter => self.enter()?,
            // The clause was renamed in OpenMP 5.2.
            Kind::To
                if matches!(
                    directive,
                    OmpDirectiveKind::DeclareTarget | OmpDirectiveKind::BeginDeclareTarget
                ) =>
            {
                self.enter()?
            }
            Kind::To => self.to()?,
            Kind::From => self.from()?,
            Kind::Map => self.map()?,
            Kind::Affinity => self.affinity()?,
            Kind::Depend => self.depend()?,
            Kind::Doacross => self.doacross()?,

            Kind::Device => self.device()?,
            Kind::NumThreads => self.num_threads()?,
            Kind::NumTeams => self.num_teams()?,
            Kind::Grainsize => {
                let (is_strict, grain) = self.strict_value()?;
                ClauseData::Grainsize {
                    modifier: is_strict.then_some(GrainsizeModifier::Strict),
                    grain,
                }
            }
            Kind::NumTasks => {
                let (is_strict, num) = self.strict_value()?;
                ClauseData::NumTasks {
                    modifier: is_strict.then_some(NumTasksModifier::Strict),
                    num,
                }
            }
            Kind::Firstprivate => {
                let (modifier, items) = self.modified_variables(
                    "`saved`",
                    &[(Keyword::Saved, FirstprivateModifier::Saved)],
                )?;
                ClauseData::Firstprivate { modifier, items }
            }
            Kind::Lastprivate => {
                let (modifier, items) = self.modified_variables(
                    "`conditional`",
                    &[(Keyword::Conditional, LastprivateModifier::Conditional)],
                )?;
                ClauseData::Lastprivate { modifier, items }
            }
            Kind::Allocate => self.allocate()?,
            Kind::Aligned => self.aligned()?,
            Kind::Linear => self.linear()?,
            Kind::Schedule => self.schedule()?,
            Kind::DistSchedule => self.dist_schedule()?,
            Kind::Defaultmap => self.defaultmap()?,
            Kind::Default => match self.default_sharing()? {
                Some(data) => data,
                None => return Ok(None),
            },

            Kind::Detach => ClauseData::Detach {
                event: self.parenthesized(Self::variable)?,
            },
            Kind::Use => ClauseData::Use {
                interop_var: self.parenthesized(Self::variable)?,
            },
            Kind::Destroy => ClauseData::Destroy {
                variable: self.optional(Self::variable)?,
            },
            Kind::DepobjUpdate => self.depobj_update()?,

            Kind::Bind => ClauseData::Bind(self.parenthesized(|parser| {
                parser.choice(
                    "`teams`, `parallel` or `thread`",
                    &[
                        (Keyword::Teams, BindModifier::Teams),
                        (Keyword::Parallel, BindModifier::Parallel),
                        (Keyword::Thread, BindModifier::Thread),
                    ],
                )
            })?),
            Kind::ProcBind => ClauseData::ProcBind(self.parenthesized(|parser| {
                parser.choice(
                    "`primary`, `close` or `spread`",
                    &[
                        (Keyword::Primary, ProcBind::Primary),
                        (Keyword::Master, ProcBind::Primary),
                        (Keyword::Close, ProcBind::Close),
                        (Keyword::Spread, ProcBind::Spread),
                    ],
                )
            })?),
            Kind::DeviceType => ClauseData::DeviceType(self.parenthesized(|parser| {
                parser.choice(
                    "`host`, `nohost` or `any`",
                    &[
                        (Keyword::Host, DeviceType::Host),
                        (Keyword::Nohost, DeviceType::Nohost),
                        (Keyword::Any, DeviceType::Any),
                    ],
                )
            })?),
            Kind::At => ClauseData::At(self.parenthesized(|parser| {
                parser.choice(
                    "`compilation` or `execution`",
                    &[
                        (Keyword::Compilation, AtKind::Compilation),
                        (Keyword::Execution, AtKind::Execution),
                    ],
                )
            })?),
            Kind::Severity => ClauseData::Severity(self.parenthesized(|parser| {
                parser.choice(
                    "`fatal` or `warning`",
                    &[
                        (Keyword::Fatal, SeverityKind::Fatal),
                        (Keyword::Warning, SeverityKind::Warning),
                    ],
                )
            })?),
            Kind::Threadset => ClauseData::Threadset(self.parenthesized(|parser| {
                parser.choice(
                    "`omp_pool` or `omp_team`",
                    &[
                        (Keyword::OmpPool, ThreadsetKind::OmpPool),
                        (Keyword::OmpTeam, ThreadsetKind::OmpTeam),
                    ],
                )
            })?),
            Kind::Memscope => ClauseData::Memscope(self.parenthesized(|parser| {
                parser.choice(
                    "`all`, `cgroup` or `device`",
                    &[
                        (Keyword::All, MemscopeKind::All),
                        (Keyword::Cgroup, MemscopeKind::Cgroup),
                        (Keyword::Device, MemscopeKind::Device),
                    ],
                )
            })?),
            Kind::Order => self.order()?,
            Kind::AtomicDefaultMemOrder => ClauseData::Requirement {
                requirement: RequireModifier::AtomicDefaultMemOrder(
                    self.parenthesized(Self::memory_order_name)?,
                ),
                required: None,
            },
            Kind::Fail => ClauseData::Fail {
                order: self
                    .optional(Self::memory_order_name)?
                    .unwrap_or(MemoryOrder::SeqCst),
            },
            _ => return Ok(None),
        }))
    }

    /// Something in parentheses, if there are any
    fn optional<T>(
        &mut self,
        rule: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Option<T>, ParseError> {
        if self.at(&TokenKind::LeftParen) {
            self.parenthesized(rule).map(Some)
        } else {
            Ok(None)
        }
    }

    /// One expression. A comma ends it.
    fn value(&mut self) -> Result<Expression, ParseError> {
        let expression = self.assignment_expression()?;
        Ok(self.finish(expression))
    }

    /// An integer expression. A literal shows already whether it is in the
    /// range.
    fn integer(&mut self, range: IntegerRange) -> Result<Expression, ParseError> {
        let error = self.invalid_clause(ClauseError::NotInRange(range));
        let value = self.value()?;
        let is_in_range = match known_integer(value.ast()) {
            KnownInteger::Unknown => true,
            KnownInteger::OtherType => false,
            KnownInteger::Negative => range == IntegerRange::All,
            KnownInteger::Value(value) => match range {
                IntegerRange::All | IntegerRange::NonNegative => true,
                IntegerRange::Positive => value > 0,
                IntegerRange::PowerOfTwo => value.is_power_of_two(),
            },
        };
        if is_in_range { Ok(value) } else { Err(error) }
    }

    fn text(&mut self) -> Result<Expression, ParseError> {
        let error = self.invalid_clause(ClauseError::NotString);
        let value = self.value()?;
        if is_literal_of_other_type(value.ast()) {
            return Err(error);
        }
        Ok(value)
    }

    fn variable(&mut self) -> Result<Variable, ParseError> {
        let error = self.unexpected("variable");
        Variable::from_expression(self.value()?).map_err(|_| error)
    }

    /// A list of variables and Fortran's common blocks
    fn variables(&mut self) -> Result<Vec<ClauseItem>, ParseError> {
        self.parenthesized(Self::variable_list)
    }

    fn variable_list(&mut self) -> Result<Vec<ClauseItem>, ParseError> {
        self.list(|parser| {
            let error = parser.unexpected("variable");
            match parser.clause_item()? {
                ClauseItem::Expression(_) => Err(error),
                item => Ok(item),
            }
        })
    }

    /// One of several keywords
    fn choice<T: Copy>(
        &mut self,
        expected: &'static str,
        choices: &[(Keyword, T)],
    ) -> Result<T, ParseError> {
        let keyword = self.kind().keyword();
        let Some((_, meaning)) = choices.iter().find(|(name, _)| keyword == Some(*name)) else {
            return Err(self.unexpected(expected));
        };
        self.advance();
        Ok(*meaning)
    }

    fn memory_order_name(&mut self) -> Result<MemoryOrder, ParseError> {
        self.choice(
            "memory order",
            &[
                (Keyword::SeqCst, MemoryOrder::SeqCst),
                (Keyword::AcqRel, MemoryOrder::AcqRel),
                (Keyword::Release, MemoryOrder::Release),
                (Keyword::Acquire, MemoryOrder::Acquire),
                (Keyword::Relaxed, MemoryOrder::Relaxed),
            ],
        )
    }

    fn memory_order(&mut self, order: MemoryOrder) -> Result<ClauseData, ParseError> {
        Ok(ClauseData::MemoryOrder {
            order,
            use_semantics: self.optional(Self::value)?,
        })
    }

    fn atomic_operation(&mut self, op: AtomicOp) -> Result<ClauseData, ParseError> {
        Ok(ClauseData::AtomicOperation {
            op,
            use_semantics: self.optional(Self::value)?,
        })
    }

    fn extended_atomic(&mut self, kind: ExtendedAtomicKind) -> Result<ClauseData, ParseError> {
        Ok(ClauseData::ExtendedAtomic {
            kind,
            use_semantics: self.optional(Self::value)?,
        })
    }

    fn requirement(&mut self, requirement: RequireModifier) -> Result<ClauseData, ParseError> {
        Ok(ClauseData::Requirement {
            requirement,
            required: self.optional(Self::value)?,
        })
    }

    /// The positions 1 to n of n loops in a new order
    fn permutation(&mut self) -> Result<Vec<Expression>, ParseError> {
        let error = self.invalid_clause(ClauseError::NotPermutation);
        let positions = self
            .parenthesized(|parser| parser.list(|parser| parser.integer(IntegerRange::Positive)))?;
        let mut is_used = vec![false; positions.len()];
        for position in &positions {
            let KnownInteger::Value(value) = known_integer(position.ast()) else {
                continue;
            };
            let place = usize::try_from(value - 1)
                .ok()
                .and_then(|index| is_used.get_mut(index));
            if place.is_none_or(|is_used| std::mem::replace(is_used, true)) {
                return Err(error);
            }
        }
        if positions.len() < 2 {
            return Err(error);
        }
        Ok(positions)
    }

    /// A list of numbers with `omp_fill` in one place
    fn counts(&mut self) -> Result<Vec<OmpCount>, ParseError> {
        let error = self.invalid_clause(ClauseError::NotOneFill);
        let counts = self.parenthesized(|parser| {
            parser.list(|parser| {
                if parser.kind().keyword() == Some(Keyword::OmpFill) {
                    parser.advance();
                    return Ok(OmpCount::Fill);
                }
                let count = parser.integer(IntegerRange::NonNegative)?;
                Ok(OmpCount::Expression(Box::new(count)))
            })
        })?;
        let fills = counts.iter().filter(|count| **count == OmpCount::Fill);
        if fills.count() == 1 {
            Ok(counts)
        } else {
            Err(error)
        }
    }

    /// `(automap : list)` in Fortran, or `(list)`
    fn enter(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            let automap = parser.language() == HostLanguage::Fortran
                && parser.kind().keyword() == Some(Keyword::Automap)
                && *parser.next_kind() == TokenKind::Colon;
            if automap {
                parser.advance();
                parser.advance();
            }
            Ok(ClauseData::Enter {
                automap,
                items: parser.variable_list()?,
            })
        })
    }

    /// Whether modifiers stand here: a colon follows, but not as a part of an
    /// expression.
    fn at_modifiers(&self) -> bool {
        let mut depth = 0_usize;
        let mut conditions = 0_usize;
        for kind in self.kinds() {
            match kind {
                TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace => depth += 1,
                TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => {
                    let Some(outer) = depth.checked_sub(1) else {
                        return false;
                    };
                    depth = outer;
                }
                TokenKind::Question if depth == 0 => conditions += 1,
                TokenKind::Colon if depth == 0 => {
                    let Some(outer) = conditions.checked_sub(1) else {
                        return true;
                    };
                    conditions = outer;
                }
                _ => {}
            }
        }
        false
    }

    /// The keyword in front of a colon, if there is one
    fn modifier<T: Copy>(
        &mut self,
        expected: &'static str,
        choices: &[(Keyword, T)],
    ) -> Result<Option<T>, ParseError> {
        if !self.at_modifiers() {
            return Ok(None);
        }
        let modifier = self.choice(expected, choices)?;
        self.expect(&TokenKind::Colon)?;
        Ok(Some(modifier))
    }

    /// `([strict :] value)`
    fn strict_value(&mut self) -> Result<(bool, Expression), ParseError> {
        self.parenthesized(|parser| {
            let strict = parser.modifier("`strict`", &[(Keyword::Strict, ())])?;
            Ok((strict.is_some(), parser.value()?))
        })
    }

    /// `([modifier :] list)`
    fn modified_variables<T: Copy>(
        &mut self,
        expected: &'static str,
        choices: &[(Keyword, T)],
    ) -> Result<(Option<T>, Vec<ClauseItem>), ParseError> {
        self.parenthesized(|parser| {
            let modifier = parser.modifier(expected, choices)?;
            Ok((modifier, parser.variable_list()?))
        })
    }

    /// `([ancestor :] value)`
    fn device(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            let modifier = parser.modifier(
                "`ancestor` or `device_num`",
                &[
                    (Keyword::Ancestor, DeviceModifier::Ancestor),
                    (Keyword::DeviceNum, DeviceModifier::DeviceNum),
                ],
            )?;
            Ok(ClauseData::Device {
                modifier,
                device_num: parser.value()?,
            })
        })
    }

    /// `([strict :] list of numbers)`
    fn num_threads(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            let strict = parser.modifier("`strict`", &[(Keyword::Strict, ())])?;
            Ok(ClauseData::NumThreads {
                strict: strict.is_some(),
                nthreads: parser.list(|parser| parser.integer(IntegerRange::Positive))?,
            })
        })
    }

    /// `([lower :] upper)`
    fn num_teams(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            let error = parser.invalid_clause(ClauseError::LowerBoundAboveUpperBound);
            let lower_bound = if parser.at_modifiers() {
                let lower = parser.integer(IntegerRange::Positive)?;
                parser.expect(&TokenKind::Colon)?;
                Some(lower)
            } else {
                None
            };
            let upper_bound = parser.integer(IntegerRange::Positive)?;
            let lower = lower_bound.as_ref().map(|lower| known_integer(lower.ast()));
            if let (Some(KnownInteger::Value(lower)), KnownInteger::Value(upper)) =
                (lower, known_integer(upper_bound.ast()))
                && lower > upper
            {
                return Err(error);
            }
            Ok(ClauseData::NumTeams {
                lower_bound,
                upper_bound,
            })
        })
    }

    /// `(allocator : list)` or `(allocator(…), align(…) : list)`
    fn allocate(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            let mut allocator = None;
            let mut alignment = None;
            let mut source_syntax = AllocateSourceSyntax::Unmodified;
            if parser.at_modifiers() {
                if parser.at_call_of(Keyword::Allocator) || parser.at_call_of(Keyword::Align) {
                    source_syntax = AllocateSourceSyntax::Modifiers;
                    parser.list(|parser| {
                        if parser.at_call_of(Keyword::Allocator) {
                            parser.set(&mut allocator, |parser| {
                                parser.advance();
                                parser.parenthesized(Self::value)
                            })
                        } else if parser.at_call_of(Keyword::Align) {
                            parser.set(&mut alignment, |parser| {
                                parser.advance();
                                parser.parenthesized(|parser| {
                                    parser.integer(IntegerRange::PowerOfTwo)
                                })
                            })
                        } else {
                            Err(parser.unexpected("`allocator(…)` or `align(…)`"))
                        }
                    })?;
                } else {
                    source_syntax = AllocateSourceSyntax::SimpleAllocator;
                    allocator = Some(parser.value()?);
                }
                parser.expect(&TokenKind::Colon)?;
            }
            Ok(ClauseData::Allocate {
                allocator,
                alignment,
                items: parser.variable_list()?,
                source_syntax,
            })
        })
    }

    /// `(list [: alignment])`
    fn aligned(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            let items = parser.variable_list()?;
            let alignment = if parser.eat(&TokenKind::Colon) {
                Some(parser.integer(IntegerRange::PowerOfTwo)?)
            } else {
                None
            };
            Ok(ClauseData::Aligned { items, alignment })
        })
    }

    /// `(list : val, step(2))`, `(list : 2)` or, up to OpenMP 5.1,
    /// `(val(list) : 2)`
    fn linear(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            if let Some(modifier) = parser.linear_modifier()
                && *parser.next_kind() == TokenKind::LeftParen
            {
                parser.advance();
                let items = parser.parenthesized(Self::linear_items)?;
                let step = if parser.eat(&TokenKind::Colon) {
                    Some(parser.value()?)
                } else {
                    None
                };
                return Ok(ClauseData::Linear {
                    modifier: Some(modifier),
                    items,
                    step,
                    source_syntax: LinearSourceSyntax::ModifierPrefix,
                });
            }
            let items = parser.linear_items()?;
            let mut modifier = None;
            let mut step = None;
            let mut source_syntax = LinearSourceSyntax::Historical;
            if parser.eat(&TokenKind::Colon) {
                if parser.at_linear_modifier() {
                    source_syntax = LinearSourceSyntax::CanonicalModifiers;
                    parser.list(|parser| match parser.linear_modifier() {
                        Some(value) => parser.set(&mut modifier, |parser| {
                            parser.advance();
                            Ok(value)
                        }),
                        None if parser.at_call_of(Keyword::Step) => {
                            parser.set(&mut step, |parser| {
                                parser.advance();
                                parser.parenthesized(Self::value)
                            })
                        }
                        None => Err(parser.unexpected("`val`, `ref`, `uval` or `step(…)`")),
                    })?;
                } else {
                    step = Some(parser.value()?);
                }
            }
            Ok(ClauseData::Linear {
                modifier,
                items,
                step,
                source_syntax,
            })
        })
    }

    fn linear_items(&mut self) -> Result<Vec<ClauseItem>, ParseError> {
        self.list(|parser| {
            let error = parser.unexpected("variable");
            match parser.clause_item()? {
                ClauseItem::Expression(_) | ClauseItem::FortranCommonBlock(_) => Err(error),
                item => Ok(item),
            }
        })
    }

    fn linear_modifier(&self) -> Option<LinearModifier> {
        match self.kind().keyword()? {
            Keyword::Val => Some(LinearModifier::Val),
            Keyword::Ref => Some(LinearModifier::Ref),
            Keyword::Uval => Some(LinearModifier::Uval),
            _ => None,
        }
    }

    /// Whether the entry is a modifier as a whole. A variable or a function can
    /// also have its name, as in `linear(x : step)` or `linear(x : val + 1)`.
    fn at_linear_modifier(&self) -> bool {
        let mut kinds = self.kinds();
        if self.linear_modifier().is_some() {
            kinds.next();
        } else if self.at_call_of(Keyword::Step) {
            kinds.next();
            let mut depth = 0_usize;
            for kind in kinds.by_ref() {
                match kind {
                    TokenKind::LeftParen => depth += 1,
                    TokenKind::RightParen if depth == 1 => break,
                    TokenKind::RightParen => depth -= 1,
                    _ => {}
                }
            }
        } else {
            return false;
        }
        matches!(kinds.next(), Some(TokenKind::Comma | TokenKind::RightParen))
    }

    /// `([modifiers :] kind [, chunk size])`
    fn schedule(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            let error = parser.invalid_clause(ClauseError::ConflictingModifiers);
            let mut modifiers = Vec::new();
            if parser.at_modifiers() {
                parser.list(|parser| {
                    let repeated = parser.invalid_clause(ClauseError::RepeatedModifier);
                    let modifier = parser.choice(
                        "`monotonic`, `nonmonotonic` or `simd`",
                        &[
                            (Keyword::Monotonic, ScheduleModifier::Monotonic),
                            (Keyword::Nonmonotonic, ScheduleModifier::Nonmonotonic),
                            (Keyword::Simd, ScheduleModifier::Simd),
                        ],
                    )?;
                    if modifiers.contains(&modifier) {
                        return Err(repeated);
                    }
                    modifiers.push(modifier);
                    Ok(())
                })?;
                parser.expect(&TokenKind::Colon)?;
            }
            if modifiers.contains(&ScheduleModifier::Monotonic)
                && modifiers.contains(&ScheduleModifier::Nonmonotonic)
            {
                return Err(error);
            }
            let kind = parser.choice(
                "kind of schedule",
                &[
                    (Keyword::Static, ScheduleKind::Static),
                    (Keyword::Dynamic, ScheduleKind::Dynamic),
                    (Keyword::Guided, ScheduleKind::Guided),
                    (Keyword::Auto, ScheduleKind::Auto),
                    (Keyword::Runtime, ScheduleKind::Runtime),
                ],
            )?;
            let error = parser.invalid_clause(ClauseError::ChunkWithoutUse);
            let chunk_size = parser.chunk_size()?;
            if chunk_size.is_some() && matches!(kind, ScheduleKind::Auto | ScheduleKind::Runtime) {
                return Err(error);
            }
            Ok(ClauseData::Schedule {
                kind,
                modifiers,
                chunk_size,
            })
        })
    }

    fn dist_schedule(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            Ok(ClauseData::DistSchedule {
                kind: parser.choice("`static`", &[(Keyword::Static, ScheduleKind::Static)])?,
                chunk_size: parser.chunk_size()?,
            })
        })
    }

    fn chunk_size(&mut self) -> Result<Option<Expression>, ParseError> {
        if self.eat(&TokenKind::Comma) {
            self.value().map(Some)
        } else {
            Ok(None)
        }
    }

    /// `(behavior [: category])`
    fn defaultmap(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            let behavior = parser.choice(
                "behavior of `defaultmap`",
                &[
                    (Keyword::Alloc, DefaultmapBehavior::Alloc),
                    (Keyword::To, DefaultmapBehavior::To),
                    (Keyword::From, DefaultmapBehavior::From),
                    (Keyword::Tofrom, DefaultmapBehavior::Tofrom),
                    (Keyword::Firstprivate, DefaultmapBehavior::Firstprivate),
                    (Keyword::None, DefaultmapBehavior::None),
                    (Keyword::Default, DefaultmapBehavior::Default),
                    (Keyword::Present, DefaultmapBehavior::Present),
                    (Keyword::Private, DefaultmapBehavior::Private),
                    (Keyword::SelfWord, DefaultmapBehavior::SelfMap),
                    (Keyword::Storage, DefaultmapBehavior::Storage),
                ],
            )?;
            Ok(ClauseData::Defaultmap {
                behavior,
                category: parser.variable_category()?,
            })
        })
    }

    /// `(sharing [: category])`, or nothing if the clause of a metadirective
    /// names another directive
    fn default_sharing(&mut self) -> Result<Option<ClauseData>, ParseError> {
        let choices = [
            (Keyword::Shared, DefaultKind::Shared),
            (Keyword::None, DefaultKind::None),
            (Keyword::Private, DefaultKind::Private),
            (Keyword::Firstprivate, DefaultKind::Firstprivate),
        ];
        let next = self.next_kind().keyword();
        if !choices.iter().any(|(name, _)| next == Some(*name)) {
            return Ok(None);
        }
        self.parenthesized(|parser| {
            let kind = parser.choice("data-sharing attribute", &choices)?;
            Ok(Some(ClauseData::Default {
                category: parser.variable_category()?,
                kind,
            }))
        })
    }

    /// `[: category]`
    fn variable_category(&mut self) -> Result<Option<DefaultmapCategory>, ParseError> {
        if !self.eat(&TokenKind::Colon) {
            return Ok(None);
        }
        if self.language() != HostLanguage::Fortran
            && self.kind().keyword() == Some(Keyword::Allocatable)
        {
            return Err(self.error(ParseErrorKind::NotAvailableInProfile("`allocatable`")));
        }
        let category = self.choice(
            "category of variables",
            &[
                (Keyword::Scalar, DefaultmapCategory::Scalar),
                (Keyword::Aggregate, DefaultmapCategory::Aggregate),
                (Keyword::Pointer, DefaultmapCategory::Pointer),
                (Keyword::All, DefaultmapCategory::All),
                (Keyword::Allocatable, DefaultmapCategory::Allocatable),
            ],
        )?;
        Ok(Some(category))
    }

    /// Reads a modifier that a clause can have once.
    fn set<T>(
        &mut self,
        modifier: &mut Option<T>,
        rule: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<(), ParseError> {
        if modifier.is_some() {
            return Err(self.invalid_clause(ClauseError::RepeatedModifier));
        }
        *modifier = Some(rule(self)?);
        Ok(())
    }

    /// Whether `keyword(` stands here
    fn at_call_of(&self, keyword: Keyword) -> bool {
        self.kind().keyword() == Some(keyword) && *self.next_kind() == TokenKind::LeftParen
    }

    fn invalid_clause(&self, error: ClauseError) -> ParseError {
        self.error(ParseErrorKind::InvalidClause(error))
    }

    /// `(inout)`, and since OpenMP 6.0 `(inout : object)`
    fn depobj_update(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            let dependence = parser.choice(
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
            let variable = if parser.eat(&TokenKind::Colon) {
                Some(parser.variable()?)
            } else {
                None
            };
            Ok(ClauseData::DepobjUpdate {
                dependence,
                variable,
            })
        })
    }

    /// `(concurrent)` or `(reproducible : concurrent)`
    fn order(&mut self) -> Result<ClauseData, ParseError> {
        self.parenthesized(|parser| {
            let modifier = if *parser.next_kind() == TokenKind::Colon {
                let modifier = parser.choice(
                    "`reproducible` or `unconstrained`",
                    &[
                        (Keyword::Reproducible, OrderModifier::Reproducible),
                        (Keyword::Unconstrained, OrderModifier::Unconstrained),
                    ],
                )?;
                parser.advance();
                Some(modifier)
            } else {
                None
            };
            let kind = parser.choice(
                "`concurrent`",
                &[(Keyword::Concurrent, OrderKind::Concurrent)],
            )?;
            Ok(ClauseData::Order { modifier, kind })
        })
    }
}

/// What an expression says about its value: only that of a literal, perhaps
/// with a sign, is known without the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KnownInteger {
    Unknown,
    OtherType,
    Negative,
    Value(u128),
}

fn known_integer(expression: &Expr) -> KnownInteger {
    match &expression.kind {
        ExprKind::Parenthesized(inner) => known_integer(inner),
        ExprKind::Literal(Literal::Integer(integer)) => KnownInteger::Value(integer.value),
        ExprKind::Literal(_) => KnownInteger::OtherType,
        ExprKind::Unary {
            op: UnaryOp::Plus,
            operand,
        } => known_integer(operand),
        ExprKind::Unary {
            op: UnaryOp::Minus,
            operand,
        } => match known_integer(operand) {
            KnownInteger::Value(1..) => KnownInteger::Negative,
            // `-(-1)` isn't worth a look.
            KnownInteger::Negative => KnownInteger::Unknown,
            other => other,
        },
        _ => KnownInteger::Unknown,
    }
}

/// Whether the expression is a literal, but no string
fn is_literal_of_other_type(expression: &Expr) -> bool {
    match &expression.kind {
        ExprKind::Parenthesized(inner) => is_literal_of_other_type(inner),
        ExprKind::Literal(literal) => !matches!(literal, Literal::String(_)),
        ExprKind::Unary {
            op: UnaryOp::Plus | UnaryOp::Minus | UnaryOp::LogicalNot | UnaryOp::BitwiseNot,
            operand,
        } => is_literal_of_other_type(operand),
        _ => false,
    }
}
