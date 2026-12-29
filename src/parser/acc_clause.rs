//! OpenACC clauses.

use super::shared::broken_rule;
use crate::ast::{
    AccBindTarget, AccClause, AccClauseKind, AccClausePayload, AccClauseSourceAlias,
    AccCollapseClause, AccCopyClause, AccCopyKind, AccCreateClause, AccCreateKind, AccDataClause,
    AccDataKind, AccDataModifier, AccDefaultKind, AccDeviceType, AccDirectiveKind, AccGangArgument,
    AccGangClause, AccReductionClause, AccReductionOperator, AccSizeExpression, AccVectorClause,
    AccWaitClause, AccWorkerClause,
};
use crate::host::parser::Parser;
use crate::host::{HostLanguage, ParseError, ParseErrorKind, TokenKind};
use crate::ir::{ClauseError, ClauseItem, Expression, IntegerRange};
use crate::keyword::Keyword;

impl Parser<'_> {
    /// `name [(argument)]`
    pub(super) fn acc_clause(
        &mut self,
        directive: AccDirectiveKind,
    ) -> Result<AccClause, ParseError> {
        let span = self.span();
        let named = self
            .kind()
            .keyword()
            .and_then(|name| clause_of(name, directive));
        let Some((kind, alias)) = named else {
            return Err(self.unexpected("clause"));
        };
        self.advance();
        let payload = if self.at(&TokenKind::LeftParen) {
            if has_no_argument(kind) {
                let argument = ParseErrorKind::TrailingToken(self.kind().description());
                return Err(self.error(argument));
            }
            self.parenthesized(|parser| parser.acc_clause_argument(kind, directive))?
        } else {
            bare_clause(kind, directive)
                .ok_or_else(|| self.unexpected(TokenKind::LeftParen.description()))?
        };
        AccClause::new(kind, payload, alias, span).map_err(|error| broken_rule(span, error))
    }

    /// What stands in the parentheses of a clause
    fn acc_clause_argument(
        &mut self,
        kind: AccClauseKind,
        directive: AccDirectiveKind,
    ) -> Result<AccClausePayload, ParseError> {
        use AccClauseKind as Kind;
        use AccClausePayload as Payload;
        use AccDataModifier as Modifier;

        Ok(match kind {
            Kind::Copy => {
                let modifiers = [
                    Modifier::Always,
                    Modifier::AlwaysIn,
                    Modifier::AlwaysOut,
                    Modifier::Capture,
                ];
                self.acc_copy(AccCopyKind::Copy, &modifiers)?
            }
            Kind::CopyIn => {
                let modifiers = [
                    Modifier::Always,
                    Modifier::AlwaysIn,
                    Modifier::Readonly,
                    Modifier::Capture,
                ];
                self.acc_copy(AccCopyKind::CopyIn, &modifiers)?
            }
            Kind::CopyOut => {
                let modifiers = [
                    Modifier::Always,
                    Modifier::AlwaysOut,
                    Modifier::Zero,
                    Modifier::Capture,
                ];
                self.acc_copy(AccCopyKind::CopyOut, &modifiers)?
            }
            Kind::Create => {
                let modifiers = self.acc_data_modifiers(&[Modifier::Zero, Modifier::Capture])?;
                Payload::Create(AccCreateClause::new(
                    AccCreateKind::Create,
                    modifiers,
                    self.variables()?,
                ))
            }
            Kind::Attach => self.acc_data(AccDataKind::Attach)?,
            Kind::Delete => self.acc_data(AccDataKind::Delete)?,
            Kind::Detach => self.acc_data(AccDataKind::Detach)?,
            Kind::Device => self.acc_data(AccDataKind::Device)?,
            Kind::DeviceResident => self.acc_data(AccDataKind::DeviceResident)?,
            Kind::Link => self.acc_data(AccDataKind::Link)?,
            Kind::UseDevice => self.acc_data(AccDataKind::UseDevice)?,

            Kind::Firstprivate | Kind::NoCreate | Kind::Private => Payload::ItemList {
                kind,
                items: self.variables()?,
            },
            Kind::DevicePtr | Kind::Present => Payload::ItemList {
                kind,
                items: self.acc_variables()?,
            },
            Kind::SelfClause if directive == AccDirectiveKind::Update => Payload::ItemList {
                kind,
                items: self.variables()?,
            },
            Kind::Async
            | Kind::DefaultAsync
            | Kind::DeviceNum
            | Kind::If
            | Kind::NumWorkers
            | Kind::SelfClause
            | Kind::VectorLength => Payload::Expression {
                kind,
                value: self.value()?,
            },

            Kind::Bind => Payload::Bind(self.bind_target()?),
            Kind::Collapse => {
                let is_forced = self.eat_label(Keyword::Force);
                Payload::Collapse(AccCollapseClause::new(is_forced, self.value()?))
            }
            Kind::Default => Payload::Default(self.choice(
                "`none` or `present`",
                &[
                    (Keyword::None, AccDefaultKind::None),
                    (Keyword::Present, AccDefaultKind::Present),
                ],
            )?),
            Kind::DeviceType => Payload::DeviceType(self.list(Self::device_type)?),
            Kind::Gang => Payload::Gang(self.gang()?),
            Kind::NumGangs => Payload::NumGangs(self.num_gangs(directive)?),
            Kind::Reduction => {
                let operator = self.acc_reduction_operator()?;
                self.expect(&TokenKind::Colon)?;
                Payload::Reduction(AccReductionClause::new(operator, self.acc_variables()?))
            }
            Kind::Tile => Payload::Tile(self.list(|parser| parser.size(IntegerRange::Positive))?),
            Kind::Vector if self.eat_label(Keyword::Length) => {
                Payload::Vector(AccVectorClause::Length(Box::new(self.value()?)))
            }
            Kind::Vector => Payload::Vector(AccVectorClause::Expression(Box::new(self.value()?))),
            Kind::Wait => {
                let (devnum, queues, has_keyword) = self.queues()?;
                Payload::Wait(AccWaitClause::new(devnum, queues, has_keyword))
            }
            Kind::Worker if self.eat_label(Keyword::Num) => {
                Payload::Worker(AccWorkerClause::Num(Box::new(self.value()?)))
            }
            Kind::Worker => Payload::Worker(AccWorkerClause::Expression(Box::new(self.value()?))),

            Kind::Auto
            | Kind::Capture
            | Kind::Finalize
            | Kind::IfPresent
            | Kind::Independent
            | Kind::NoHost
            | Kind::Read
            | Kind::Seq
            | Kind::Update
            | Kind::Write => return Err(self.unexpected("clause with an argument")),
        })
    }

    /// `name :`
    fn eat_label(&mut self, name: Keyword) -> bool {
        let found = self.kind().keyword() == Some(name) && *self.next_kind() == TokenKind::Colon;
        if found {
            self.skip(2);
        }
        found
    }

    /// `[devnum : number :] [queues :] queues` or `devnum : number`, and whether
    /// `queues` is there.  The specification describes the second form with the
    /// routine `acc_wait_all_device`.
    pub(super) fn queues(
        &mut self,
    ) -> Result<(Option<Expression>, Vec<Expression>, bool), ParseError> {
        let devnum = if self.eat_label(Keyword::Devnum) {
            let devnum = self.value()?;
            if self.at(&TokenKind::RightParen) {
                return Ok((Some(devnum), Vec::new(), false));
            }
            self.expect(&TokenKind::Colon)?;
            Some(devnum)
        } else {
            None
        };
        let has_keyword = self.eat_label(Keyword::Queues);
        Ok((devnum, self.list(Self::value)?, has_keyword))
    }

    fn acc_copy(
        &mut self,
        kind: AccCopyKind,
        modifiers: &[AccDataModifier],
    ) -> Result<AccClausePayload, ParseError> {
        let modifiers = self.acc_data_modifiers(modifiers)?;
        let variables = self.variables()?;
        Ok(AccClausePayload::Copy(AccCopyClause::new(
            kind, modifiers, variables,
        )))
    }

    fn acc_data(&mut self, kind: AccDataKind) -> Result<AccClausePayload, ParseError> {
        let variables = self.variables()?;
        Ok(AccClausePayload::Data(AccDataClause::new(kind, variables)))
    }

    /// `[modifier [, modifier] … :]`
    fn acc_data_modifiers(
        &mut self,
        permitted: &[AccDataModifier],
    ) -> Result<Vec<AccDataModifier>, ParseError> {
        let mut modifiers = Vec::new();
        if !self.at_modifiers() {
            return Ok(modifiers);
        }
        loop {
            let unexpected = self.unexpected("modifier of this clause");
            let repeated = self.invalid_clause(ClauseError::RepeatedModifier);
            let modifier = self.choice(
                "modifier",
                &[
                    (Keyword::Always, AccDataModifier::Always),
                    (Keyword::Alwaysin, AccDataModifier::AlwaysIn),
                    (Keyword::Alwaysout, AccDataModifier::AlwaysOut),
                    (Keyword::Capture, AccDataModifier::Capture),
                    (Keyword::Readonly, AccDataModifier::Readonly),
                    (Keyword::Zero, AccDataModifier::Zero),
                ],
            )?;
            if !permitted.contains(&modifier) {
                return Err(unexpected);
            }
            if modifiers.contains(&modifier) {
                return Err(repeated);
            }
            modifiers.push(modifier);
            if !self.eat(&TokenKind::Comma) {
                self.expect(&TokenKind::Colon)?;
                return Ok(modifiers);
            }
        }
    }

    /// A list of variables without Fortran's common blocks
    fn acc_variables(&mut self) -> Result<Vec<ClauseItem>, ParseError> {
        self.list(|parser| {
            let error = parser.unexpected("variable");
            match parser.clause_item()? {
                ClauseItem::Expression(_) | ClauseItem::FortranCommonBlock(_) => Err(error),
                item => Ok(item),
            }
        })
    }

    fn bind_target(&mut self) -> Result<AccBindTarget, ParseError> {
        if let TokenKind::String(name) = self.kind() {
            self.advance();
            return Ok(AccBindTarget::StringLiteral(name.clone()));
        }
        Ok(AccBindTarget::Name(self.identifier("name or string")?))
    }

    /// `*`, or a name whose case has no meaning, even in C and C++
    fn device_type(&mut self) -> Result<AccDeviceType, ParseError> {
        let name = self
            .word()
            .and_then(|word| Keyword::from_text_of_any_case(word.identifier().as_str()));
        let device_type = match name {
            Some(Keyword::Default) => AccDeviceType::Default,
            Some(Keyword::Host) => AccDeviceType::Host,
            Some(Keyword::Multicore) => AccDeviceType::Multicore,
            _ if self.at(&TokenKind::Star) => AccDeviceType::Wildcard,
            _ => return Ok(AccDeviceType::Named(self.identifier("type of a device")?)),
        };
        self.advance();
        Ok(device_type)
    }

    fn gang(&mut self) -> Result<AccGangClause, ParseError> {
        let mut arguments = Vec::new();
        loop {
            let repeated = self.invalid_clause(ClauseError::RepeatedModifier);
            let argument = if self.eat_label(Keyword::Num) {
                AccGangArgument::Num(Box::new(self.value()?))
            } else if self.eat_label(Keyword::Dim) {
                AccGangArgument::Dim(Box::new(self.value()?))
            } else if self.eat_label(Keyword::Static) {
                AccGangArgument::Static(self.size(IntegerRange::All)?)
            } else {
                AccGangArgument::Positional(Box::new(self.value()?))
            };
            if arguments.iter().any(|other| is_same_role(&argument, other)) {
                return Err(repeated);
            }
            arguments.push(argument);
            if !self.eat(&TokenKind::Comma) {
                return Ok(AccGangClause::new(arguments));
            }
        }
    }

    /// A number for each dimension of the gangs.  `kernels` has only one.
    fn num_gangs(&mut self, directive: AccDirectiveKind) -> Result<Vec<Expression>, ParseError> {
        let dimensions = match directive {
            AccDirectiveKind::Kernels | AccDirectiveKind::KernelsLoop => 1,
            _ => 3,
        };
        let mut numbers = vec![self.value()?];
        while numbers.len() < dimensions && self.eat(&TokenKind::Comma) {
            numbers.push(self.value()?);
        }
        Ok(numbers)
    }

    /// A size, or `*`
    fn size(&mut self, range: IntegerRange) -> Result<AccSizeExpression, ParseError> {
        let is_whole = matches!(self.next_kind(), TokenKind::Comma | TokenKind::RightParen);
        if self.at(&TokenKind::Star) && is_whole {
            self.advance();
            return Ok(AccSizeExpression::Automatic);
        }
        Ok(AccSizeExpression::Expression(Box::new(
            self.integer(range)?,
        )))
    }

    fn acc_reduction_operator(&mut self) -> Result<AccReductionOperator, ParseError> {
        use AccReductionOperator as Operator;

        let is_fortran = self.language() == HostLanguage::Fortran;
        let operator = match self.kind() {
            TokenKind::Plus => Operator::Add,
            TokenKind::Star => Operator::Mul,
            TokenKind::Ampersand => Operator::BitAnd,
            TokenKind::Pipe => Operator::BitOr,
            TokenKind::Caret => Operator::BitXor,
            TokenKind::LogicalAnd if is_fortran => Operator::FortAnd,
            TokenKind::LogicalAnd => Operator::LogAnd,
            TokenKind::LogicalOr if is_fortran => Operator::FortOr,
            TokenKind::LogicalOr => Operator::LogOr,
            TokenKind::LogicalEqv => Operator::FortEqv,
            TokenKind::LogicalNeqv => Operator::FortNeqv,
            kind => match kind.keyword() {
                Some(Keyword::Max) => Operator::Max,
                Some(Keyword::Min) => Operator::Min,
                Some(Keyword::Iand) if is_fortran => Operator::FortIand,
                Some(Keyword::Ior) if is_fortran => Operator::FortIor,
                Some(Keyword::Ieor) if is_fortran => Operator::FortIeor,
                _ => return Err(self.unexpected("reduction operator")),
            },
        };
        self.advance();
        Ok(operator)
    }
}

/// The clause that a word names, and the older name if it is one
fn clause_of(
    name: Keyword,
    directive: AccDirectiveKind,
) -> Option<(AccClauseKind, Option<AccClauseSourceAlias>)> {
    use AccClauseKind as Kind;
    use AccClauseSourceAlias as Alias;

    let (kind, alias) = match name {
        Keyword::Pcopy => (Kind::Copy, Alias::PCopy),
        Keyword::PresentOrCopy => (Kind::Copy, Alias::PresentOrCopy),
        Keyword::Pcopyin => (Kind::CopyIn, Alias::PCopyIn),
        Keyword::PresentOrCopyin => (Kind::CopyIn, Alias::PresentOrCopyIn),
        Keyword::Pcopyout => (Kind::CopyOut, Alias::PCopyOut),
        Keyword::PresentOrCopyout => (Kind::CopyOut, Alias::PresentOrCopyOut),
        Keyword::Pcreate => (Kind::Create, Alias::PCreate),
        Keyword::PresentOrCreate => (Kind::Create, Alias::PresentOrCreate),
        Keyword::Host if directive == AccDirectiveKind::Update => {
            (Kind::SelfClause, Alias::UpdateHost)
        }
        Keyword::Dtype => return Some((Kind::DeviceType, None)),
        name => return Some((Kind::from_keyword(name)?, None)),
    };
    Some((kind, Some(alias)))
}

const fn has_no_argument(kind: AccClauseKind) -> bool {
    use AccClauseKind as Kind;

    matches!(
        kind,
        Kind::Auto
            | Kind::Capture
            | Kind::Finalize
            | Kind::IfPresent
            | Kind::Independent
            | Kind::NoHost
            | Kind::Read
            | Kind::Seq
            | Kind::Update
            | Kind::Write
    )
}

/// What a clause without parentheses says, if it does not need any
fn bare_clause(kind: AccClauseKind, directive: AccDirectiveKind) -> Option<AccClausePayload> {
    match kind {
        AccClauseKind::Gang => Some(AccClausePayload::Gang(AccGangClause::new(Vec::new()))),
        AccClauseKind::Vector => Some(AccClausePayload::Vector(AccVectorClause::Bare)),
        AccClauseKind::Worker => Some(AccClausePayload::Worker(AccWorkerClause::Bare)),
        AccClauseKind::Wait => Some(AccClausePayload::Wait(AccWaitClause::new(
            None,
            Vec::new(),
            false,
        ))),
        AccClauseKind::SelfClause if directive == AccDirectiveKind::Update => None,
        AccClauseKind::Async | AccClauseKind::SelfClause => Some(AccClausePayload::Bare { kind }),
        kind => has_no_argument(kind).then_some(AccClausePayload::Bare { kind }),
    }
}

/// Whether two arguments of `gang` say the same.  A plain one is the number.
const fn is_same_role(first: &AccGangArgument, second: &AccGangArgument) -> bool {
    use AccGangArgument::{Dim, Num, Positional, Static};

    matches!(
        (first, second),
        (Positional(_) | Num(_), Positional(_) | Num(_))
            | (Dim(_), Dim(_))
            | (Static(_), Static(_))
    )
}
