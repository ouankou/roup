//! The arguments of OpenMP directives, which stand before the clauses: lists of
//! names and the declarations of reductions, inductions, mappers and variants.

use super::shared::Commas;
use crate::ast::{
    OmpClauseSourceSeparator, OmpConstructType, OmpCppOperatorFunctionId, OmpCppReductionOperator,
    OmpDeclareInduction, OmpDeclareMapper, OmpDeclareReduction, OmpDeclareReductionSyntax,
    OmpDeclareTargetListItem, OmpDeclareVariantTarget, OmpDirectiveKind, OmpDirectiveParameter,
    OmpFlushListItem, OmpFortranAssignment, OmpFortranReductionIntrinsic, OmpIdExpression,
    OmpInductionIdentifier, OmpInductionTypeSpecifier, OmpInductorExpression, OmpMapperId,
    OmpReductionCombiner, OmpReductionIdentifier, OmpReductionInitializer, OmpSimdTarget,
    OmpStorageListItem,
};
use crate::host::parser::Parser;
use crate::host::{
    Expr, ExprKind, FortranArgument, HostLanguage, MemberAccess, ParseError, ParseErrorKind,
    TokenKind, TypeName, UnaryOp,
};
use crate::ir::{
    ClauseError, ClauseItem, DependIterator, Expression, Identifier, LValue, Variable,
};
use crate::keyword::Keyword;

/// `identifier : types`, and before OpenMP 6.0 `: combiner`
struct ReductionDeclaration {
    identifier: OmpReductionIdentifier,
    type_names: Vec<TypeName>,
    combiner: Option<OmpReductionCombiner>,
}

/// What combines or steps a value
enum StylizedExpression {
    COrCpp(Expression),
    FortranAssignment(Box<OmpFortranAssignment>),
    FortranCall(Expression),
}

impl Parser<'_> {
    /// What stands between the name of a directive and its clauses
    pub(super) fn omp_directive_arguments(
        &mut self,
        kind: OmpDirectiveKind,
    ) -> Result<Option<OmpDirectiveParameter>, ParseError> {
        use OmpDirectiveKind as Kind;
        use OmpDirectiveParameter as Argument;

        let is_optional = matches!(
            kind,
            Kind::Critical
                | Kind::DeclareSimd
                | Kind::DeclareTarget
                | Kind::Depobj
                | Kind::EndCritical
                | Kind::Flush
        );
        if is_optional && !self.at(&TokenKind::LeftParen) {
            return Ok(None);
        }
        Ok(Some(match kind {
            Kind::Cancel | Kind::CancellationPoint => Argument::Construct(self.construct_type()?),
            Kind::Allocate => Argument::AllocateList(self.names(Self::storage)?),
            Kind::Threadprivate => Argument::ThreadprivateList(self.names(Self::storage)?),
            Kind::Groupprivate => Argument::GroupprivateList(self.names(Self::storage)?),
            Kind::DeclareTarget => Argument::DeclareTargetList(self.names(Self::declared_target)?),
            Kind::Flush => Argument::FlushList(self.names(Self::flushed)?),
            Kind::Depobj => Argument::Depobj(self.parenthesized(Self::depend_object)?),
            Kind::Critical | Kind::EndCritical => Argument::CriticalSection(
                self.parenthesized(|parser| parser.identifier("name of a critical section"))?,
            ),
            Kind::DeclareSimd => Argument::DeclareSimd(self.parenthesized(Self::simd_target)?),
            Kind::DeclareMapper => {
                Argument::DeclareMapper(self.parenthesized(Self::mapper_declaration)?)
            }
            Kind::DeclareVariant => {
                Argument::DeclareVariant(self.parenthesized(Self::variant_target)?)
            }
            Kind::DeclareInduction => {
                Argument::DeclareInduction(self.parenthesized(Self::induction_declaration)?)
            }
            _ => return Ok(None),
        }))
    }

    /// A list in parentheses
    fn names<T>(
        &mut self,
        item: impl FnMut(&mut Self) -> Result<T, ParseError>,
    ) -> Result<Vec<T>, ParseError> {
        self.parenthesized(|parser| parser.list(item))
    }

    /// The arguments of `declare reduction`, to which its clauses belong, too
    pub(super) fn declare_reduction(
        &mut self,
        commas: Commas,
    ) -> Result<OmpDirectiveParameter, ParseError> {
        use OmpDeclareReductionSyntax as Syntax;

        let declaration = self.parenthesized(Self::reduction_declaration)?;
        let mut combiner = declaration
            .combiner
            .map(|combiner| (combiner, Syntax::InlineCombiner));
        let mut initializer = None;
        let mut first_separator = None;
        self.clauses(commas, |parser, separator| {
            first_separator.get_or_insert(separator);
            let repeated = parser.invalid_clause(ClauseError::RepeatedClause);
            let is_repeated = match parser.kind().keyword() {
                Some(Keyword::Combiner) => {
                    parser.advance();
                    let clause = parser.parenthesized(Self::reduction_combiner)?;
                    combiner.replace((clause, Syntax::CombinerClause)).is_some()
                }
                Some(Keyword::Initializer) => {
                    parser.advance();
                    let clause = parser.parenthesized(Self::reduction_initializer)?;
                    initializer.replace(clause).is_some()
                }
                _ => return Err(parser.unexpected("`combiner` or `initializer`")),
            };
            if is_repeated { Err(repeated) } else { Ok(()) }
        })?;
        let Some((combiner, syntax)) = combiner else {
            return Err(self.invalid_clause(ClauseError::NoCombiner));
        };
        Ok(OmpDirectiveParameter::DeclareReduction(Box::new(
            OmpDeclareReduction::new(
                declaration.identifier,
                declaration.type_names,
                combiner,
                initializer,
                syntax,
                first_separator.unwrap_or(OmpClauseSourceSeparator::Space),
            ),
        )))
    }

    fn construct_type(&mut self) -> Result<OmpConstructType, ParseError> {
        let construct = match self.kind().keyword() {
            Some(Keyword::Parallel) => OmpConstructType::Parallel,
            Some(Keyword::Sections) => OmpConstructType::Sections,
            Some(Keyword::For | Keyword::Do) => OmpConstructType::For,
            Some(Keyword::Taskgroup) => OmpConstructType::Taskgroup,
            _ => return Err(self.unexpected("construct that can be cancelled")),
        };
        self.advance();
        Ok(construct)
    }

    fn storage(&mut self) -> Result<OmpStorageListItem, ParseError> {
        Ok(match self.common_block()? {
            Some(name) => OmpStorageListItem::FortranCommonBlock(name),
            None => OmpStorageListItem::Name(self.name()?),
        })
    }

    fn declared_target(&mut self) -> Result<OmpDeclareTargetListItem, ParseError> {
        Ok(match self.common_block()? {
            Some(name) => OmpDeclareTargetListItem::FortranCommonBlock(name),
            None => OmpDeclareTargetListItem::Name(self.name()?),
        })
    }

    fn flushed(&mut self) -> Result<OmpFlushListItem, ParseError> {
        Ok(match self.clause_item()? {
            ClauseItem::Identifier(name) => OmpFlushListItem::Identifier(name),
            ClauseItem::Variable(variable) => OmpFlushListItem::Variable(variable),
            ClauseItem::FortranCommonBlock(name) => OmpFlushListItem::FortranCommonBlock(name),
        })
    }

    fn depend_object(&mut self) -> Result<Expression, ParseError> {
        let start = self.unexpected("depend object");
        let expression = self.assignment_expression()?;
        match LValue::from_expression(self.finish(expression)) {
            Ok(object) => Ok(object.into_expression()),
            Err(_) => Err(start),
        }
    }

    fn simd_target(&mut self) -> Result<OmpSimdTarget, ParseError> {
        if self.language() != HostLanguage::Fortran {
            return Err(self.error(ParseErrorKind::UnsupportedConstruct(
                "only a `declare simd` directive in Fortran names a procedure",
            )));
        }
        Ok(OmpSimdTarget::new(self.identifier("name of a procedure")?))
    }

    /// A variable or one of Fortran's common blocks
    pub(crate) fn clause_item(&mut self) -> Result<ClauseItem, ParseError> {
        if let Some(name) = self.common_block()? {
            return Ok(ClauseItem::FortranCommonBlock(name));
        }
        let error = self.unexpected("variable");
        ClauseItem::from_expression(self.value()?).ok_or(error)
    }

    /// `/name/` in Fortran
    pub(super) fn common_block(&mut self) -> Result<Option<Identifier>, ParseError> {
        if self.language() != HostLanguage::Fortran || !self.eat(&TokenKind::Slash) {
            return Ok(None);
        }
        let name = self.identifier("name of a common block")?;
        self.expect(&TokenKind::Slash)?;
        Ok(Some(name))
    }

    /// `[type] name = first : last [: step]`
    pub(super) fn iterator(&mut self) -> Result<DependIterator, ParseError> {
        let (type_name, name) = if *self.next_kind() == TokenKind::Equal {
            (None, self.identifier("name of an iterator")?)
        } else {
            let (type_name, name) = self.declaration()?;
            (Some(type_name), name)
        };
        self.expect(&TokenKind::Equal)?;
        let first = self.assignment_expression()?;
        self.expect(&TokenKind::Colon)?;
        let last = self.assignment_expression()?;
        let step = if self.eat(&TokenKind::Colon) {
            Some(self.assignment_expression()?)
        } else {
            None
        };
        Ok(DependIterator::new(
            type_name,
            name,
            self.finish(first),
            self.finish(last),
            step.map(|step| self.finish(step)),
        ))
    }

    pub(super) fn mapper(&mut self) -> Result<OmpMapperId, ParseError> {
        if self.kind().keyword() == Some(Keyword::Default) {
            self.advance();
            Ok(OmpMapperId::Default)
        } else {
            Ok(OmpMapperId::User(self.identifier("name of a mapper")?))
        }
    }

    /// `[identifier :] type name`
    fn mapper_declaration(&mut self) -> Result<OmpDeclareMapper, ParseError> {
        let identifier = if !self.at_label() {
            None
        } else {
            Some(self.mapper()?)
        };
        if identifier.is_some() {
            self.expect(&TokenKind::Colon)?;
        }
        let (type_name, variable) = self.declaration()?;
        Ok(OmpDeclareMapper::new(identifier, type_name, variable))
    }

    /// `[base :] variant`
    fn variant_target(&mut self) -> Result<OmpDeclareVariantTarget, ParseError> {
        let base = if self.at_label() {
            let base = self.identifier("name of the base function")?;
            self.expect(&TokenKind::Colon)?;
            Some(base)
        } else {
            None
        };
        Ok(OmpDeclareVariantTarget::new(base, self.name()?))
    }

    /// `identifier : types`
    fn induction_declaration(&mut self) -> Result<OmpDeclareInduction, ParseError> {
        let identifier = self.induction_identifier()?;
        self.expect(&TokenKind::Colon)?;
        let types = self.list(Self::induction_type)?;
        Ok(OmpDeclareInduction::new(identifier, types))
    }

    /// A type for the variable and the step, or `(variable, step)`
    fn induction_type(&mut self) -> Result<OmpInductionTypeSpecifier, ParseError> {
        if !self.at(&TokenKind::LeftParen) {
            return Ok(OmpInductionTypeSpecifier::Same(self.type_name()?));
        }
        self.parenthesized(|parser| {
            let variable = parser.type_name()?;
            parser.expect(&TokenKind::Comma)?;
            let step = parser.type_name()?;
            Ok(OmpInductionTypeSpecifier::Pair { variable, step })
        })
    }

    pub(super) fn induction_identifier(&mut self) -> Result<OmpInductionIdentifier, ParseError> {
        let identifier = match self.kind() {
            TokenKind::Plus => OmpInductionIdentifier::Add,
            TokenKind::Star => OmpInductionIdentifier::Multiply,
            TokenKind::FortranDefinedOperator(name) => {
                OmpInductionIdentifier::DefinedOperator(name.clone())
            }
            _ => return Ok(OmpInductionIdentifier::Name(self.id_expression()?)),
        };
        self.advance();
        Ok(identifier)
    }

    fn reduction_declaration(&mut self) -> Result<ReductionDeclaration, ParseError> {
        let identifier = self.reduction_identifier()?;
        self.expect(&TokenKind::Colon)?;
        let type_names = self.list(Self::type_name)?;
        let combiner = if self.eat(&TokenKind::Colon) {
            Some(self.reduction_combiner()?)
        } else {
            None
        };
        Ok(ReductionDeclaration {
            identifier,
            type_names,
            combiner,
        })
    }

    pub(super) fn reduction_identifier(&mut self) -> Result<OmpReductionIdentifier, ParseError> {
        use OmpFortranReductionIntrinsic as Intrinsic;
        use OmpReductionIdentifier as Identifier;

        let is_fortran = self.language() == HostLanguage::Fortran;
        let identifier = match self.kind() {
            TokenKind::Plus => Identifier::Add,
            TokenKind::Minus => Identifier::Subtract,
            TokenKind::Star => Identifier::Multiply,
            TokenKind::Ampersand => Identifier::BitwiseAnd,
            TokenKind::Pipe => Identifier::BitwiseOr,
            TokenKind::Caret => Identifier::BitwiseXor,
            TokenKind::LogicalAnd if is_fortran => Identifier::FortranLogicalAnd,
            TokenKind::LogicalAnd => Identifier::LogicalAnd,
            TokenKind::LogicalOr if is_fortran => Identifier::FortranLogicalOr,
            TokenKind::LogicalOr => Identifier::LogicalOr,
            TokenKind::LogicalEqv => Identifier::FortranLogicalEqv,
            TokenKind::LogicalNeqv => Identifier::FortranLogicalNeqv,
            TokenKind::FortranDefinedOperator(name) => {
                Identifier::FortranDefinedOperator(name.clone())
            }
            kind => {
                let keyword = kind.keyword();
                let name = self.id_expression()?;
                let is_simple = matches!(&name, OmpIdExpression::Name(name)
                    if name.simple_identifier().is_some());
                return Ok(match keyword {
                    Some(Keyword::Max) if is_simple => Identifier::Max,
                    Some(Keyword::Min) if is_simple => Identifier::Min,
                    Some(Keyword::Iand) if is_fortran => {
                        Identifier::FortranIntrinsic(Intrinsic::Iand)
                    }
                    Some(Keyword::Ior) if is_fortran => {
                        Identifier::FortranIntrinsic(Intrinsic::Ior)
                    }
                    Some(Keyword::Ieor) if is_fortran => {
                        Identifier::FortranIntrinsic(Intrinsic::Ieor)
                    }
                    _ => Identifier::Name(name),
                });
            }
        };
        self.advance();
        Ok(identifier)
    }

    fn id_expression(&mut self) -> Result<OmpIdExpression, ParseError> {
        Ok(match self.operator_function()? {
            Some(function) => OmpIdExpression::CppOperatorFunction(function),
            None => OmpIdExpression::Name(self.name()?),
        })
    }

    /// `scope::operator+`, or nothing if there is another name
    fn operator_function(&mut self) -> Result<Option<OmpCppOperatorFunctionId>, ParseError> {
        let Some((root, scope)) = self.scope_of_operator()? else {
            return Ok(None);
        };
        let operator = match self.kind() {
            TokenKind::Plus => OmpCppReductionOperator::Add,
            TokenKind::Minus => OmpCppReductionOperator::Subtract,
            TokenKind::Star => OmpCppReductionOperator::Multiply,
            TokenKind::Ampersand => OmpCppReductionOperator::BitwiseAnd,
            TokenKind::Pipe => OmpCppReductionOperator::BitwiseOr,
            TokenKind::Caret => OmpCppReductionOperator::BitwiseXor,
            TokenKind::LogicalAnd => OmpCppReductionOperator::LogicalAnd,
            TokenKind::LogicalOr => OmpCppReductionOperator::LogicalOr,
            _ => return Err(self.unexpected("operator of a reduction")),
        };
        self.advance();
        Ok(Some(OmpCppOperatorFunctionId::new(root, scope, operator)))
    }

    fn reduction_combiner(&mut self) -> Result<OmpReductionCombiner, ParseError> {
        let expected = "assignment to `omp_out` or call of a subroutine";
        Ok(match self.stylized_expression(Keyword::OmpOut, expected)? {
            StylizedExpression::COrCpp(expression) => {
                OmpReductionCombiner::COrCppExpression(expression)
            }
            StylizedExpression::FortranAssignment(assignment) => {
                OmpReductionCombiner::FortranAssignment(assignment)
            }
            StylizedExpression::FortranCall(call) => {
                OmpReductionCombiner::FortranSubroutineCall(call)
            }
        })
    }

    pub(super) fn inductor(&mut self) -> Result<OmpInductorExpression, ParseError> {
        let expected = "assignment to `omp_var` or call of a subroutine";
        Ok(match self.stylized_expression(Keyword::OmpVar, expected)? {
            StylizedExpression::COrCpp(expression) => {
                OmpInductorExpression::COrCppExpression(expression)
            }
            StylizedExpression::FortranAssignment(assignment) => {
                OmpInductorExpression::FortranAssignment(assignment)
            }
            StylizedExpression::FortranCall(call) => {
                OmpInductorExpression::FortranSubroutineCall(call)
            }
        })
    }

    /// An expression, or in Fortran an assignment to the variable or a part of
    /// it or the call of a subroutine
    fn stylized_expression(
        &mut self,
        variable: Keyword,
        expected: &'static str,
    ) -> Result<StylizedExpression, ParseError> {
        let start = self.unexpected(expected);
        let expression = self.expression()?;
        if self.language() != HostLanguage::Fortran {
            return Ok(StylizedExpression::COrCpp(self.finish(expression)));
        }
        if self.at(&TokenKind::Equal) {
            return match self.fortran_assignment(expression, variable)? {
                Some(assignment) => Ok(StylizedExpression::FortranAssignment(assignment)),
                None => Err(start),
            };
        }
        match &expression.kind {
            ExprKind::FortranApply { designator, .. }
                if designator.simple_identifier().is_some() =>
            {
                Ok(StylizedExpression::FortranCall(self.finish(expression)))
            }
            _ => Err(start),
        }
    }

    /// The rest of an assignment, or nothing if it changes something else than
    /// the variable
    fn fortran_assignment(
        &mut self,
        target: Expr,
        variable: Keyword,
    ) -> Result<Option<Box<OmpFortranAssignment>>, ParseError> {
        self.expect(&TokenKind::Equal)?;
        let value = self.expression()?;
        if !is_part_of(&target, variable) {
            return Ok(None);
        }
        let Ok(target) = Variable::from_expression(self.finish(target)) else {
            return Ok(None);
        };
        Ok(Some(Box::new(OmpFortranAssignment::new(
            target,
            self.finish(value),
        ))))
    }

    fn reduction_initializer(&mut self) -> Result<OmpReductionInitializer, ParseError> {
        let is_cpp = self.language() == HostLanguage::Cpp;
        let is_fortran = self.language() == HostLanguage::Fortran;
        let start = self.unexpected("initializer of `omp_priv`");
        if !is_fortran && self.kind().keyword() == Some(Keyword::OmpPriv) {
            match self.next_kind() {
                TokenKind::Equal => {
                    self.advance();
                    self.advance();
                    let value = self.initializer()?;
                    return Ok(if is_cpp {
                        OmpReductionInitializer::CppCopy(value)
                    } else {
                        OmpReductionInitializer::CAssignment(value)
                    });
                }
                TokenKind::LeftBrace if is_cpp => {
                    self.advance();
                    return Ok(OmpReductionInitializer::CppList(self.initializer_list()?));
                }
                _ => {}
            }
        }
        let expression = self.expression()?;
        if is_fortran && self.at(&TokenKind::Equal) {
            let is_whole = expression.simple_identifier().is_some();
            return match self.fortran_assignment(expression, Keyword::OmpPriv)? {
                Some(assignment) if is_whole => {
                    Ok(OmpReductionInitializer::FortranAssignment(assignment))
                }
                _ => Err(start),
            };
        }
        match &expression.kind {
            ExprKind::Call { callee, .. } if is_cpp && names(callee, Keyword::OmpPriv) => {
                Ok(OmpReductionInitializer::CppDirect(self.finish(expression)))
            }
            ExprKind::Call { callee, arguments }
                if matches!(callee.kind, ExprKind::Name(_))
                    && arguments.iter().any(|argument| {
                        is_address_of_private(argument)
                            || is_cpp && names(argument, Keyword::OmpPriv)
                    }) =>
            {
                Ok(OmpReductionInitializer::COrCppFunctionCall(
                    self.finish(expression),
                ))
            }
            ExprKind::FortranApply {
                designator,
                arguments,
            } if designator.simple_identifier().is_some()
                && arguments.iter().any(|argument| match argument {
                    FortranArgument::Positional(value) | FortranArgument::Keyword { value, .. } => {
                        names(value, Keyword::OmpPriv)
                    }
                    FortranArgument::Section(_) => false,
                }) =>
            {
                Ok(OmpReductionInitializer::FortranSubroutineCall(
                    self.finish(expression),
                ))
            }
            _ => Err(start),
        }
    }

    pub(super) fn finish(&self, expression: Expr) -> Expression {
        Expression::from_ast(expression, self.profile())
    }
}

/// Whether the expression is the name, perhaps in parentheses.
fn names(expression: &Expr, name: Keyword) -> bool {
    match &expression.kind {
        ExprKind::Parenthesized(inner) => names(inner, name),
        _ => expression
            .simple_identifier()
            .is_some_and(|identifier| identifier.is(name)),
    }
}

fn is_address_of_private(expression: &Expr) -> bool {
    match &expression.kind {
        ExprKind::Parenthesized(inner) => is_address_of_private(inner),
        ExprKind::Unary {
            op: UnaryOp::AddressOf,
            operand,
        } => names(operand, Keyword::OmpPriv),
        _ => false,
    }
}

/// Whether the expression is the variable or a component of it.
fn is_part_of(expression: &Expr, variable: Keyword) -> bool {
    match &expression.kind {
        ExprKind::Member {
            base,
            access: MemberAccess::FortranComponent,
            ..
        } => is_part_of(base, variable),
        _ => expression
            .simple_identifier()
            .is_some_and(|identifier| identifier.is(variable)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Initializer;
    use crate::parser::parse_openmp;
    use crate::version::{HostLanguageProfile, SourceForm};

    fn reduction(source: &str) -> OmpDeclareReduction {
        let host = HostLanguageProfile::latest(HostLanguage::C);
        let directive = parse_openmp(source, SourceForm::Pragma, host).expect("valid directive");
        assert!(directive.clauses().is_empty());
        match directive.parameter() {
            Some(OmpDirectiveParameter::DeclareReduction(reduction)) => (**reduction).clone(),
            other => panic!("unexpected argument {other:?}"),
        }
    }

    #[test]
    fn a_reduction_owns_its_clauses() {
        let inline = reduction(
            "#pragma omp declare reduction(min : struct point : minproc(&omp_out, &omp_in)) \
             initializer(omp_priv = init(1, 2))",
        );
        assert_eq!(inline.identifier().to_string(), "min");
        assert_eq!(inline.type_names().len(), 1);
        assert_eq!(inline.type_names()[0].to_string(), "struct point");
        assert_eq!(inline.combiner().to_string(), "minproc(&omp_out, &omp_in)");
        let initializer = inline.initializer().map(ToString::to_string);
        assert_eq!(initializer.as_deref(), Some("omp_priv = init(1, 2)"));

        let clauses = reduction(
            "#pragma omp declare_reduction(min : struct point) \
             initializer(omp_priv = init(1, 2)), combiner(minproc(&omp_out, &omp_in))",
        );
        assert_eq!(clauses.combiner(), inline.combiner());
        assert_eq!(clauses.initializer(), inline.initializer());
    }

    #[test]
    fn a_reduction_can_have_an_initializer_in_braces() {
        let reduction = reduction(
            "#pragma omp declare reduction(min : struct point : minproc(&omp_out, &omp_in)) \
             initializer(omp_priv = { 1, 2 })",
        );
        assert!(matches!(
            reduction.initializer(),
            Some(OmpReductionInitializer::CAssignment(Initializer::List(list)))
                if list.elements.len() == 2
        ));
    }
}
