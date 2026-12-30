//! Expressions: a Pratt parser with the operators of all host languages.

use super::name::NameContext;
use super::{Context, ParseError, ParseErrorKind, Parser};
use crate::host::ast::{
    AlignofOperator, ArraySection, AssignmentOp, BinaryOp, CastStyle, ConstructorArguments, Expr,
    ExprKind, FortranArgument, GenericAssociation, HostLanguage, Identifier, InitializerList,
    Literal, MemberAccess, PostfixOp, QualifiedName, SectionSemantics, Subscript, TypeOrExpression,
    UnaryOp,
};
use crate::host::lexer::TokenKind;
use crate::host::types::{CType, CTypeKind, TypeName, TypeNameKind};
use crate::keyword::Keyword;
use crate::source::Span;
use crate::version::{CStandard, CppStandard, FortranStandard};

/// An operator between two operands
enum InfixOperator {
    Binary(BinaryOp),
    Assignment(AssignmentOp),
    /// `?`, whose second operand ends at `:`
    Conditional,
    FortranDefined(Identifier),
}

enum PrefixOperator {
    Unary(UnaryOp),
    FortranDefined(Identifier),
}

impl Parser<'_> {
    /// Assignments bind to the right.
    const ASSIGNMENT: u8 = 2;
    const CONDITIONAL: u8 = 3;

    pub(crate) fn expression(&mut self) -> Result<Expr, ParseError> {
        self.binding_power(0)
    }

    /// An expression that ends at a comma
    pub(crate) fn assignment_expression(&mut self) -> Result<Expr, ParseError> {
        self.binding_power(match self.language {
            HostLanguage::C | HostLanguage::Cpp => Self::ASSIGNMENT,
            HostLanguage::Fortran => 0,
        })
    }

    /// An expression without assignments that ends at a comma
    pub(crate) fn constant_expression(&mut self) -> Result<Expr, ParseError> {
        self.binding_power(match self.language {
            HostLanguage::C | HostLanguage::Cpp => Self::CONDITIONAL,
            HostLanguage::Fortran => 0,
        })
    }

    /// The operand of a cast in C and C++
    pub(crate) fn cast_expression(&mut self) -> Result<Expr, ParseError> {
        self.binding_power(Self::C_PREFIX)
    }

    /// An expression whose operators bind at least as tightly as `minimum`
    fn binding_power(&mut self, minimum: u8) -> Result<Expr, ParseError> {
        self.nested(|parser| {
            let start = parser.span();
            let mut left = parser.prefix()?;
            loop {
                if parser.at_postfix() {
                    let kind = parser.postfix(left)?;
                    left = Expr::new(parser.through(start), kind);
                    continue;
                }
                let Some((operator, left_power, right_power)) = parser.infix_operator() else {
                    break;
                };
                if left_power < minimum {
                    break;
                }
                let kind = parser.infix(operator, left, right_power)?;
                left = Expr::new(parser.through(start), kind);
            }
            Ok(left)
        })
    }

    fn infix(
        &mut self,
        operator: InfixOperator,
        left: Expr,
        right_power: u8,
    ) -> Result<ExprKind, ParseError> {
        if matches!(operator, InfixOperator::Assignment(_)) && !self.is_assignable(&left) {
            return Err(ParseError {
                span: left.span,
                kind: ParseErrorKind::InvalidAssignmentTarget,
            });
        }
        self.advance();
        let left = Box::new(left);
        Ok(match operator {
            InfixOperator::Binary(op) => ExprKind::Binary {
                op,
                left,
                right: Box::new(self.binding_power(right_power)?),
            },
            InfixOperator::Assignment(op) => ExprKind::Assignment {
                op,
                target: left,
                value: Box::new(self.binding_power(right_power)?),
            },
            InfixOperator::Conditional => {
                let then_expr = Box::new(self.expression()?);
                self.expect(&TokenKind::Colon)?;
                ExprKind::Conditional {
                    condition: left,
                    then_expr,
                    else_expr: Box::new(self.binding_power(right_power)?),
                }
            }
            InfixOperator::FortranDefined(operator) => ExprKind::FortranDefinedBinary {
                operator,
                left,
                right: Box::new(self.binding_power(right_power)?),
            },
        })
    }

    fn prefix(&mut self) -> Result<Expr, ParseError> {
        let start = self.span();
        let kind = if let Some((operator, power)) = self.prefix_operator() {
            self.advance();
            let operand = self.binding_power(power)?;
            match operator {
                PrefixOperator::Unary(UnaryOp::PreIncrement | UnaryOp::PreDecrement)
                    if !self.is_assignable(&operand) =>
                {
                    return Err(ParseError {
                        span: operand.span,
                        kind: ParseErrorKind::InvalidIncrementTarget,
                    });
                }
                PrefixOperator::Unary(op) => ExprKind::Unary {
                    op,
                    operand: Box::new(operand),
                },
                PrefixOperator::FortranDefined(operator) => ExprKind::FortranDefinedUnary {
                    operator,
                    operand: Box::new(operand),
                },
            }
        } else {
            self.primary()?
        };
        Ok(Expr::new(self.through(start), kind))
    }

    fn primary(&mut self) -> Result<ExprKind, ParseError> {
        if self.at(&TokenKind::LeftParen) {
            return self.once(
                self.in_template_arguments,
                |parser| &mut parser.parentheses,
                Self::parentheses,
            );
        }
        if self.kind().name().is_some() || self.at(&TokenKind::Scope) {
            let start = self.span();
            let name = self.qualified_name(NameContext::Expression)?;
            return self.name_or_construct(start, name);
        }
        match self.kind().keyword() {
            Some(Keyword::This) => {
                self.advance();
                Ok(ExprKind::This)
            }
            Some(Keyword::Sizeof) => {
                self.advance();
                if self.at(&TokenKind::Ellipsis) {
                    return self.pack_size();
                }
                Ok(ExprKind::Sizeof(self.type_operand()?))
            }
            Some(Keyword::Alignof | Keyword::CAlignof) => self.alignof(AlignofOperator::Required),
            Some(Keyword::GnuAlignof | Keyword::GnuAlignofUnderscored) => {
                self.alignof(AlignofOperator::Preferred)
            }
            Some(Keyword::Noexcept) => {
                self.advance();
                let operand = self.parenthesized(Self::expression)?;
                Ok(ExprKind::Noexcept(Box::new(operand)))
            }
            Some(Keyword::CGeneric) => {
                self.advance();
                self.parenthesized(Self::generic_selection)
            }
            Some(Keyword::StaticCast) => self.named_cast(CastStyle::Static),
            Some(Keyword::DynamicCast) => self.named_cast(CastStyle::Dynamic),
            Some(Keyword::ConstCast) => self.named_cast(CastStyle::Const),
            Some(Keyword::ReinterpretCast) => self.named_cast(CastStyle::Reinterpret),
            Some(_) if self.language == HostLanguage::Cpp => self.construct(),
            _ => Ok(self.literal()?.kind),
        }
    }

    /// `(expression)`, `(T)operand` or `(T){value}`
    fn parentheses(&mut self) -> Result<ExprKind, ParseError> {
        let start = self.place;
        let expression = self.parenthesized(Self::expression);
        let end = self.place;
        let can_be_cast = self.language != HostLanguage::Fortran
            && match &expression {
                Ok(inner) => {
                    self.at_operand()
                        || self.at(&TokenKind::LeftBrace)
                        || self.at(&TokenKind::Scope) && self.next_kind().name().is_some()
                        || !self.is_operand_of_postfix(inner)
                }
                Err(error) => error.kind != ParseErrorKind::NestingLimitExceeded,
            };
        if can_be_cast {
            self.place = start;
            let type_name = self.parenthesized(Self::type_name);
            match (type_name, &expression) {
                (Ok(type_name), _)
                    if self.at(&TokenKind::LeftBrace) && !is_function(&type_name) =>
                {
                    return Ok(ExprKind::CompoundLiteral {
                        type_name: Box::new(type_name),
                        initializer: self.compound_initializer()?,
                    });
                }
                (Ok(type_name), _) if !is_array(&type_name) && !is_function(&type_name) => {
                    return Ok(ExprKind::Cast {
                        style: CastStyle::Parenthesized,
                        type_name: Box::new(type_name),
                        operand: Box::new(self.cast_expression()?),
                    });
                }
                // The reading that got further is the one that was meant.
                (Err(error), Err(other))
                    if error.kind == ParseErrorKind::NestingLimitExceeded
                        || error.span.start_byte() > other.span.start_byte() =>
                {
                    return Err(error);
                }
                _ => self.place = end,
            }
        }
        Ok(ExprKind::Parenthesized(Box::new(expression?)))
    }

    /// Whether the operators behind the parentheses can apply to what is in
    /// them. Those of `(T)++n` and `(T)(int)x` start the operand of a cast.
    fn is_operand_of_postfix(&mut self, inner: &Expr) -> bool {
        let end = self.place;
        let mut operand = inner.clone();
        let mut applies = true;
        while applies && self.at_postfix() {
            // In C, what an increment yields is no function.
            applies = !(self.language == HostLanguage::C
                && self.at(&TokenKind::LeftParen)
                && matches!(operand.kind, ExprKind::Postfix { .. }));
            if applies {
                match self.postfix(operand.clone()) {
                    Ok(kind) => operand.kind = kind,
                    Err(_) => applies = false,
                }
            }
        }
        applies &= !self.at_operand();
        self.place = end;
        applies
    }

    /// Whether a token follows that starts an operand and is no operator
    /// between two.
    pub(super) fn at_operand(&self) -> bool {
        matches!(
            self.kind(),
            TokenKind::Word(_)
                | TokenKind::Integer(_)
                | TokenKind::Real(_)
                | TokenKind::Character(_)
                | TokenKind::String(_)
                | TokenKind::Boolean(_)
                | TokenKind::NullPointer
                | TokenKind::LogicalNot
                | TokenKind::BitwiseNot
        )
    }

    fn named_cast(&mut self, style: CastStyle) -> Result<ExprKind, ParseError> {
        self.advance();
        Ok(ExprKind::Cast {
            style,
            type_name: Box::new(self.type_in_angle_brackets()?),
            operand: Box::new(self.parenthesized(Self::expression)?),
        })
    }

    /// The members after the type of a compound literal, which every C++
    /// compiler has as an extension
    fn compound_initializer(&mut self) -> Result<InitializerList, ParseError> {
        self.require_c_family(CStandard::C99, CppStandard::Cpp98, "compound literal")?;
        self.initializer_list()
    }

    /// A name, or `T{value}`
    fn name_or_construct(
        &mut self,
        start: Span,
        name: QualifiedName,
    ) -> Result<ExprKind, ParseError> {
        if self.language != HostLanguage::Cpp || !self.at(&TokenKind::LeftBrace) {
            return Ok(ExprKind::Name(name));
        }
        let keyword = None;
        self.value_of(start, CTypeKind::Named { keyword, name }.into())
    }

    /// `int(value)`, `typename T::type{a, b}`, or a name behind `decltype(…)::`
    fn construct(&mut self) -> Result<ExprKind, ParseError> {
        let start = self.span();
        let Some(constructed) = self.type_to_construct()? else {
            return Err(self.unexpected("expression"));
        };
        match constructed.kind {
            CTypeKind::Named {
                keyword: None,
                name,
            } => self.name_or_construct(start, name),
            _ => self.value_of(start, constructed),
        }
    }

    /// The value of a type from the arguments behind it
    fn value_of(&mut self, start: Span, constructed: CType) -> Result<ExprKind, ParseError> {
        let type_name = TypeName::new(
            self.through(start),
            self.profile,
            TypeNameKind::C(constructed),
        );
        let arguments = if self.at(&TokenKind::LeftBrace) {
            self.require_cpp11("initializer list")?;
            ConstructorArguments::Braced(self.initializer_list()?)
        } else {
            ConstructorArguments::Parenthesized(self.arguments(Self::assignment_expression)?)
        };
        Ok(ExprKind::Construct {
            type_name: Box::new(type_name),
            arguments,
        })
    }

    pub(super) fn literal(&mut self) -> Result<Expr, ParseError> {
        let literal = match self.kind() {
            TokenKind::Boolean(value) => Literal::Boolean(*value),
            TokenKind::NullPointer => Literal::NullPointer,
            TokenKind::Integer(value) => Literal::Integer(value.clone()),
            TokenKind::Real(value) => Literal::Real(value.clone()),
            TokenKind::Character(value) => Literal::Character(value.clone()),
            TokenKind::String(value) => Literal::String(value.clone()),
            _ => return Err(self.unexpected("expression")),
        };
        let span = self.span();
        self.advance();
        Ok(Expr::new(span, ExprKind::Literal(literal)))
    }

    /// The `...(pack)` behind `sizeof`
    fn pack_size(&mut self) -> Result<ExprKind, ParseError> {
        if self.language != HostLanguage::Cpp {
            return Err(self.unexpected("expression"));
        }
        self.require_cpp11("size of a parameter pack")?;
        self.advance();
        let pack = self.parenthesized(|parser| parser.identifier("name of a parameter pack"))?;
        Ok(ExprKind::SizeofPack(pack))
    }

    fn alignof(&mut self, operator: AlignofOperator) -> Result<ExprKind, ParseError> {
        self.advance();
        Ok(ExprKind::Alignof {
            operator,
            operand: self.type_operand()?,
        })
    }

    fn generic_selection(&mut self) -> Result<ExprKind, ParseError> {
        let controlling = Box::new(self.assignment_expression()?);
        self.expect(&TokenKind::Comma)?;
        let mut has_default = false;
        let associations = self.list(|parser| {
            let is_default = parser.kind().keyword() == Some(Keyword::Default);
            if is_default && std::mem::replace(&mut has_default, true) {
                return Err(parser.unexpected("type"));
            }
            let type_name = if is_default {
                parser.advance();
                None
            } else {
                Some(parser.type_name()?)
            };
            parser.expect(&TokenKind::Colon)?;
            Ok(GenericAssociation {
                type_name,
                value: parser.assignment_expression()?,
            })
        })?;
        Ok(ExprKind::GenericSelection {
            controlling,
            associations,
        })
    }

    /// The operand of `sizeof` or `alignof`. Compilers take the alignment of
    /// expressions as an extension.
    fn type_operand(&mut self) -> Result<TypeOrExpression, ParseError> {
        let start = self.place;
        if self.at(&TokenKind::LeftParen) {
            let operand =
                self.parenthesized(|parser| parser.type_or_expression(Context::Parentheses))?;
            if !self.at_postfix() && !self.at(&TokenKind::LeftBrace) {
                return Ok(operand);
            }
            // `sizeof (a)->b` takes the size of the member, and
            // `sizeof (T){1}` that of the compound literal.
            self.place = start;
        }
        let operand = self.cast_expression()?;
        Ok(TypeOrExpression::Expression(Box::new(operand)))
    }

    fn at_postfix(&self) -> bool {
        let is_fortran = self.language == HostLanguage::Fortran;
        match self.kind() {
            TokenKind::LeftParen => true,
            TokenKind::Percent => is_fortran,
            TokenKind::LeftBracket
            | TokenKind::Dot
            | TokenKind::Arrow
            | TokenKind::PlusPlus
            | TokenKind::MinusMinus => !is_fortran,
            _ => false,
        }
    }

    /// What the operator after an operand makes of it
    fn postfix(&mut self, operand: Expr) -> Result<ExprKind, ParseError> {
        let kind = self.kind();
        let op = match kind {
            TokenKind::PlusPlus => Some(PostfixOp::Increment),
            TokenKind::MinusMinus => Some(PostfixOp::Decrement),
            _ => None,
        };
        if op.is_some() && !self.is_assignable(&operand) {
            return Err(ParseError {
                span: operand.span,
                kind: ParseErrorKind::InvalidIncrementTarget,
            });
        }
        let operand = Box::new(operand);
        if let Some(op) = op {
            self.advance();
            return Ok(ExprKind::Postfix { op, operand });
        }
        let access = match kind {
            TokenKind::LeftParen if self.language == HostLanguage::Fortran => {
                return Ok(ExprKind::FortranApply {
                    designator: operand,
                    arguments: self.arguments(Self::fortran_argument)?,
                });
            }
            TokenKind::LeftParen => {
                return Ok(ExprKind::Call {
                    callee: operand,
                    arguments: self.arguments(Self::assignment_expression)?,
                });
            }
            TokenKind::LeftBracket => {
                return Ok(ExprKind::Subscript {
                    base: operand,
                    subscript: self.bracketed(Self::subscript)?,
                });
            }
            TokenKind::Dot => MemberAccess::Dot,
            TokenKind::Arrow => MemberAccess::Arrow,
            _ => MemberAccess::FortranComponent,
        };
        self.advance();
        Ok(ExprKind::Member {
            base: operand,
            access,
            member: self.member_name()?,
        })
    }

    /// Whether an assignment can change what the expression names. In C++, the
    /// types decide that for most expressions: a call and an operator of a
    /// class can give a reference.
    fn is_assignable(&self, expression: &Expr) -> bool {
        match &expression.kind {
            ExprKind::Name(_)
            | ExprKind::Member { .. }
            | ExprKind::Subscript { .. }
            | ExprKind::FortranApply { .. }
            | ExprKind::Unary {
                op: UnaryOp::Dereference,
                ..
            }
            | ExprKind::Binary {
                op: BinaryOp::MemberPointerDot | BinaryOp::MemberPointerArrow,
                ..
            }
            // It is an object of its own.
            | ExprKind::CompoundLiteral { .. } => true,
            // It is what the chosen value is.
            ExprKind::GenericSelection { associations, .. } => associations
                .iter()
                .any(|association| self.is_assignable(&association.value)),
            ExprKind::Parenthesized(inner) => self.is_assignable(inner),
            ExprKind::Literal(_)
            | ExprKind::This
            | ExprKind::Sizeof(_)
            | ExprKind::SizeofPack(_)
            | ExprKind::Alignof { .. }
            | ExprKind::Noexcept(_) => false,
            _ => self.language == HostLanguage::Cpp,
        }
    }

    fn arguments<T>(
        &mut self,
        argument: impl FnMut(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Vec<T>, ParseError> {
        self.parenthesized(|parser| {
            if parser.at(&TokenKind::RightParen) {
                Ok(Vec::new())
            } else {
                parser.list(argument)
            }
        })
    }

    pub(crate) fn subscript(&mut self) -> Result<Subscript, ParseError> {
        if self.at(&TokenKind::RightBracket) {
            return Err(self.error(ParseErrorKind::EmptySubscript));
        }
        let lower = self.section_bound(&TokenKind::RightBracket)?;
        Ok(match lower {
            Some(index) if !self.at(&TokenKind::Colon) && !self.at(&TokenKind::Scope) => {
                Subscript::Index(index)
            }
            lower => Subscript::Section(self.section(
                SectionSemantics::CLength,
                lower,
                &TokenKind::RightBracket,
            )?),
        })
    }

    fn fortran_argument(&mut self) -> Result<FortranArgument, ParseError> {
        if self.kind().name().is_some() && *self.next_kind() == TokenKind::Equal {
            self.require_fortran(FortranStandard::Fortran90, "Fortran keyword argument")?;
            let name = self.identifier("name of an argument")?;
            self.advance();
            return Ok(FortranArgument::Keyword {
                name,
                value: self.expression()?,
            });
        }
        let lower = self.section_bound(&TokenKind::RightParen)?;
        Ok(match lower {
            Some(value) if !self.at(&TokenKind::Colon) => FortranArgument::Positional(*value),
            lower => {
                self.require_fortran(FortranStandard::Fortran90, "Fortran array section")?;
                FortranArgument::Section(self.section(
                    SectionSemantics::FortranUpperBound,
                    lower,
                    &TokenKind::RightParen,
                )?)
            }
        })
    }

    /// The rest of an array section after its lower bound
    fn section(
        &mut self,
        semantics: SectionSemantics,
        lower: Option<Box<Expr>>,
        close: &TokenKind,
    ) -> Result<ArraySection, ParseError> {
        // C++ has `::` as a single token.
        let has_no_length = self.eat(&TokenKind::Scope);
        let upper_or_length = if has_no_length {
            None
        } else {
            self.expect(&TokenKind::Colon)?;
            self.section_bound(close)?
        };
        let stride = if has_no_length || self.eat(&TokenKind::Colon) {
            self.section_bound(close)?
        } else {
            None
        };
        if self.at(&TokenKind::Colon) || self.at(&TokenKind::Scope) {
            return Err(self.error(ParseErrorKind::TooManySectionColons));
        }
        Ok(ArraySection {
            semantics,
            lower,
            upper_or_length,
            stride,
        })
    }

    fn section_bound(&mut self, close: &TokenKind) -> Result<Option<Box<Expr>>, ParseError> {
        // `::` belongs to the name after it, if there is one.
        let is_missing = self.at(&TokenKind::Colon)
            || self.at(&TokenKind::Scope) && !matches!(self.next_kind(), TokenKind::Word(_))
            || self.at(close)
            || self.language == HostLanguage::Fortran && self.at(&TokenKind::Comma);
        Ok(if is_missing {
            None
        } else {
            Some(Box::new(self.expression()?))
        })
    }

    /// The operators of C bind more tightly before an operand than between two.
    const C_PREFIX: u8 = 90;

    fn prefix_operator(&self) -> Option<(PrefixOperator, u8)> {
        let is_fortran = self.language == HostLanguage::Fortran;
        let op = match self.kind() {
            TokenKind::FortranDefinedOperator(operator) => {
                return Some((PrefixOperator::FortranDefined(operator.clone()), 17));
            }
            TokenKind::Plus => UnaryOp::Plus,
            TokenKind::Minus => UnaryOp::Minus,
            TokenKind::LogicalNot => UnaryOp::LogicalNot,
            TokenKind::BitwiseNot if !is_fortran => UnaryOp::BitwiseNot,
            TokenKind::Star if !is_fortran => UnaryOp::Dereference,
            TokenKind::Ampersand if !is_fortran => UnaryOp::AddressOf,
            TokenKind::PlusPlus if !is_fortran => UnaryOp::PreIncrement,
            TokenKind::MinusMinus if !is_fortran => UnaryOp::PreDecrement,
            _ => return None,
        };
        let power = match (is_fortran, op) {
            (false, _) => Self::C_PREFIX,
            (true, UnaryOp::LogicalNot) => 7,
            (true, _) => 15,
        };
        Some((PrefixOperator::Unary(op), power))
    }

    /// The operator with its binding powers on the left and on the right
    fn infix_operator(&self) -> Option<(InfixOperator, u8, u8)> {
        if let TokenKind::FortranDefinedOperator(operator) = self.kind() {
            return Some((InfixOperator::FortranDefined(operator.clone()), 1, 2));
        }
        let (op, power) = if self.language == HostLanguage::Fortran {
            self.fortran_operator()?
        } else {
            if self.at(&TokenKind::Question) {
                // The third operand can be an assignment, but ends at a comma.
                return Some((
                    InfixOperator::Conditional,
                    Self::CONDITIONAL,
                    Self::ASSIGNMENT,
                ));
            }
            if let Some(op) = assignment_operator(self.kind()) {
                return Some((
                    InfixOperator::Assignment(op),
                    Self::ASSIGNMENT,
                    Self::ASSIGNMENT,
                ));
            }
            self.c_operator()?
        };
        // Only the power operator binds to the right.
        let right = power + u8::from(op != BinaryOp::Power);
        Some((InfixOperator::Binary(op), power, right))
    }

    fn c_operator(&self) -> Option<(BinaryOp, u8)> {
        Some(match self.kind() {
            // They close a list of template arguments.
            TokenKind::Greater | TokenKind::ShiftRight if self.in_template_arguments => {
                return None;
            }
            TokenKind::Comma => (BinaryOp::Comma, 1),
            TokenKind::LogicalOr => (BinaryOp::LogicalOr, 4),
            TokenKind::LogicalAnd => (BinaryOp::LogicalAnd, 6),
            TokenKind::Pipe => (BinaryOp::BitwiseOr, 8),
            TokenKind::Caret => (BinaryOp::BitwiseXor, 10),
            TokenKind::Ampersand => (BinaryOp::BitwiseAnd, 12),
            TokenKind::EqualEqual => (BinaryOp::Equal, 14),
            TokenKind::NotEqual => (BinaryOp::NotEqual, 14),
            TokenKind::Less => (BinaryOp::Less, 16),
            TokenKind::LessEqual => (BinaryOp::LessEqual, 16),
            TokenKind::Greater => (BinaryOp::Greater, 16),
            TokenKind::GreaterEqual => (BinaryOp::GreaterEqual, 16),
            TokenKind::ThreeWay => (BinaryOp::ThreeWay, 17),
            TokenKind::ShiftLeft => (BinaryOp::ShiftLeft, 18),
            TokenKind::ShiftRight => (BinaryOp::ShiftRight, 18),
            TokenKind::Plus => (BinaryOp::Add, 20),
            TokenKind::Minus => (BinaryOp::Subtract, 20),
            TokenKind::Star => (BinaryOp::Multiply, 22),
            TokenKind::Slash => (BinaryOp::Divide, 22),
            TokenKind::Remainder => (BinaryOp::Remainder, 22),
            TokenKind::DotStar => (BinaryOp::MemberPointerDot, 24),
            TokenKind::ArrowStar => (BinaryOp::MemberPointerArrow, 24),
            _ => return None,
        })
    }

    fn fortran_operator(&self) -> Option<(BinaryOp, u8)> {
        Some(match self.kind() {
            TokenKind::LogicalEqv => (BinaryOp::LogicalEqv, 2),
            TokenKind::LogicalNeqv => (BinaryOp::LogicalNeqv, 2),
            TokenKind::LogicalOr => (BinaryOp::LogicalOr, 4),
            TokenKind::LogicalAnd => (BinaryOp::LogicalAnd, 6),
            TokenKind::EqualEqual => (BinaryOp::Equal, 8),
            TokenKind::NotEqual => (BinaryOp::NotEqual, 8),
            TokenKind::Less => (BinaryOp::Less, 8),
            TokenKind::LessEqual => (BinaryOp::LessEqual, 8),
            TokenKind::Greater => (BinaryOp::Greater, 8),
            TokenKind::GreaterEqual => (BinaryOp::GreaterEqual, 8),
            TokenKind::Concat => (BinaryOp::Concatenate, 10),
            TokenKind::Plus => (BinaryOp::Add, 12),
            TokenKind::Minus => (BinaryOp::Subtract, 12),
            TokenKind::Star => (BinaryOp::Multiply, 14),
            TokenKind::Slash => (BinaryOp::Divide, 14),
            TokenKind::Power => (BinaryOp::Power, 16),
            _ => return None,
        })
    }
}

fn assignment_operator(token: &TokenKind) -> Option<AssignmentOp> {
    Some(match token {
        TokenKind::Equal => AssignmentOp::Assign,
        TokenKind::PlusEqual => AssignmentOp::AddAssign,
        TokenKind::MinusEqual => AssignmentOp::SubtractAssign,
        TokenKind::StarEqual => AssignmentOp::MultiplyAssign,
        TokenKind::SlashEqual => AssignmentOp::DivideAssign,
        TokenKind::RemainderEqual => AssignmentOp::RemainderAssign,
        TokenKind::ShiftLeftEqual => AssignmentOp::ShiftLeftAssign,
        TokenKind::ShiftRightEqual => AssignmentOp::ShiftRightAssign,
        TokenKind::AmpersandEqual => AssignmentOp::BitwiseAndAssign,
        TokenKind::CaretEqual => AssignmentOp::BitwiseXorAssign,
        TokenKind::PipeEqual => AssignmentOp::BitwiseOrAssign,
        _ => return None,
    })
}

fn is_array(type_name: &TypeName) -> bool {
    type_name
        .c_type()
        .is_some_and(|c_type| matches!(c_type.kind, CTypeKind::Array { .. }))
}

fn is_function(type_name: &TypeName) -> bool {
    type_name
        .c_type()
        .is_some_and(|c_type| matches!(c_type.kind, CTypeKind::Function(_)))
}
