//! The arguments of OpenMP directives, which stand before the clauses: lists of
//! names and the declarations of reductions, inductions, mappers and variants.

use super::ast_builder::AstBuildError;
use super::clause::{ClauseKind, ClauseName, LocatedClause, lookup_clause_name};
use super::directive::Directive;
use super::directive_kind::DirectiveName;
use crate::ast::{
    OmpBracedInitializer, OmpConstructType, OmpCppOperatorFunctionId, OmpCppReductionOperator,
    OmpDeclareInduction, OmpDeclareMapper, OmpDeclareReduction, OmpDeclareReductionSyntax,
    OmpDeclareTargetListItem, OmpDeclareVariantTarget, OmpDirectiveParameter, OmpFlushListItem,
    OmpFortranAssignment, OmpFortranReductionIntrinsic, OmpIdExpression, OmpInductionIdentifier,
    OmpInductionTypeSpecifier, OmpInductorExpression, OmpInitializerValue, OmpMapperId,
    OmpReductionCombiner, OmpReductionIdentifier, OmpReductionInitializer, OmpSimdTarget,
    OmpStorageListItem,
};
use crate::host::parser::{Parser, parse_all};
use crate::host::{
    Expr, ExprKind, FortranArgument, HostLanguage, MemberAccess, ParseError, ParseErrorKind,
    TokenKind, TypeName, UnaryOp,
};
use crate::ir::{
    ClauseItem, DependIterator, Expression, Identifier, LValue, ParserConfig, Variable,
};
use crate::keyword::Keyword;

pub(super) fn parse_directive_argument(
    directive: &Directive<'_>,
    config: &ParserConfig,
) -> Result<Option<OmpDirectiveParameter>, AstBuildError> {
    let Some(source) = directive.parameter.as_deref() else {
        return Ok(None);
    };
    let name = directive.name.clone();
    if name == DirectiveName::DeclareReduction {
        let reduction = parse_reduction(source, &directive.clauses, config)?;
        return Ok(Some(OmpDirectiveParameter::DeclareReduction(Box::new(
            reduction,
        ))));
    }
    if matches!(
        name,
        DirectiveName::Cancel | DirectiveName::CancellationPoint
    ) {
        let construct = parse_all(source, config.profile(), |parser| parser.construct_type())?;
        return Ok(Some(OmpDirectiveParameter::Construct(construct)));
    }
    let argument = parse_all(source, config.profile(), |parser| {
        parser.parenthesized(|parser| parser.directive_argument(&name))
    })?;
    match argument {
        Some(argument) => Ok(Some(argument)),
        None => Err(AstBuildError::ParseFailure(format!(
            "{} directive does not accept a parameter",
            name.as_str()
        ))),
    }
}

fn parse_reduction(
    source: &str,
    clauses: &[LocatedClause<'_>],
    config: &ParserConfig,
) -> Result<OmpDeclareReduction, AstBuildError> {
    let profile = config.profile();
    let declaration = parse_all(source, profile, |parser| {
        parser.parenthesized(Parser::reduction_declaration)
    })?;
    let clause = only_clause(clauses, ClauseName::Combiner)?;
    let (combiner, syntax) = match (declaration.combiner, clause) {
        (Some(combiner), None) => (combiner, OmpDeclareReductionSyntax::InlineCombiner),
        (None, Some(source)) => (
            parse_all(source, profile, |parser| parser.reduction_combiner())?,
            OmpDeclareReductionSyntax::CombinerClause,
        ),
        (Some(_), Some(_)) => {
            return Err(AstBuildError::ParseFailure(
                "historical inline declare-reduction syntax must not also specify a combiner clause"
                    .to_string(),
            ));
        }
        (None, None) => {
            return Err(AstBuildError::ParseFailure(
                "declare reduction requires exactly one combiner clause".to_string(),
            ));
        }
    };
    let initializer = only_clause(clauses, ClauseName::Initializer)?
        .map(|source| parse_all(source, profile, |parser| parser.reduction_initializer()))
        .transpose()?;
    Ok(OmpDeclareReduction::new(
        declaration.identifier,
        declaration.type_names,
        combiner,
        initializer,
        syntax,
    ))
}

/// The argument of the clause, if there is one
fn only_clause<'a>(
    clauses: &'a [LocatedClause<'_>],
    name: ClauseName,
) -> Result<Option<&'a str>, AstBuildError> {
    let mut clauses = clauses
        .iter()
        .filter(|clause| lookup_clause_name(clause.name.as_ref()) == name);
    let Some(clause) = clauses.next() else {
        return Ok(None);
    };
    if clauses.next().is_some() {
        return Err(AstBuildError::ParseFailure(format!(
            "declare reduction contains duplicate {} clauses",
            clause.name
        )));
    }
    match &clause.kind {
        ClauseKind::Parenthesized(argument) => Ok(Some(argument)),
        _ => Err(AstBuildError::ParseFailure(format!(
            "declare reduction {} clause requires parentheses",
            clause.name
        ))),
    }
}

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
    /// What the parentheses behind the name of a directive contain, or nothing
    /// if the directive takes no argument.
    fn directive_argument(
        &mut self,
        name: &DirectiveName,
    ) -> Result<Option<OmpDirectiveParameter>, ParseError> {
        use OmpDirectiveParameter as Argument;

        Ok(Some(match name {
            DirectiveName::Allocate => Argument::AllocateList(self.list(Self::storage)?),
            DirectiveName::Threadprivate => Argument::ThreadprivateList(self.list(Self::storage)?),
            DirectiveName::Groupprivate => Argument::GroupprivateList(self.list(Self::storage)?),
            DirectiveName::DeclareTarget | DirectiveName::DeclareTargetUnderscore => {
                Argument::DeclareTargetList(self.list(Self::declared_target)?)
            }
            DirectiveName::Flush => Argument::FlushList(self.list(Self::flushed)?),
            DirectiveName::Depobj => Argument::Depobj(self.depend_object()?),
            DirectiveName::Critical | DirectiveName::EndCritical => {
                Argument::CriticalSection(self.identifier("name of a critical section")?)
            }
            DirectiveName::DeclareSimd => Argument::DeclareSimd(self.simd_target()?),
            DirectiveName::DeclareMapper => Argument::DeclareMapper(self.mapper_declaration()?),
            DirectiveName::DeclareVariant => Argument::DeclareVariant(self.variant_target()?),
            DirectiveName::DeclareInduction => {
                Argument::DeclareInduction(self.induction_declaration()?)
            }
            _ => return Ok(None),
        }))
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
        let start = self.unexpected("variable");
        Ok(match self.clause_item()? {
            ClauseItem::Identifier(name) => OmpFlushListItem::Identifier(name),
            ClauseItem::Variable(variable) => OmpFlushListItem::Variable(variable),
            ClauseItem::FortranCommonBlock(name) => OmpFlushListItem::FortranCommonBlock(name),
            ClauseItem::Expression(_) => return Err(start),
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

    /// An item of a list in a clause: an expression, which often is a variable,
    /// or a common block.
    pub(crate) fn clause_item(&mut self) -> Result<ClauseItem, ParseError> {
        if let Some(name) = self.common_block()? {
            return Ok(ClauseItem::FortranCommonBlock(name));
        }
        let expression = self.assignment_expression()?;
        Ok(ClauseItem::from(self.finish(expression)))
    }

    /// `/name/` in Fortran
    fn common_block(&mut self) -> Result<Option<Identifier>, ParseError> {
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

    /// `[identifier :] type name`
    fn mapper_declaration(&mut self) -> Result<OmpDeclareMapper, ParseError> {
        let identifier = if !self.at_label() {
            None
        } else if self.kind().keyword() == Some(Keyword::Default) {
            self.advance();
            Some(OmpMapperId::Default)
        } else {
            Some(OmpMapperId::User(self.identifier("name of a mapper")?))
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
            kind => match kind.keyword().and_then(fortran_intrinsic) {
                Some(intrinsic) if is_fortran => Identifier::FortranIntrinsic(intrinsic),
                _ => return Ok(Identifier::Name(self.id_expression()?)),
            },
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
                    let value = self.initializer_value()?;
                    return Ok(if is_cpp {
                        OmpReductionInitializer::CppCopy(value)
                    } else {
                        OmpReductionInitializer::CAssignment(value)
                    });
                }
                TokenKind::LeftBrace if is_cpp => {
                    self.advance();
                    return Ok(OmpReductionInitializer::CppList(self.braced_initializer()?));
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

    fn initializer_value(&mut self) -> Result<OmpInitializerValue, ParseError> {
        if self.at(&TokenKind::LeftBrace) {
            return Ok(OmpInitializerValue::Braced(self.braced_initializer()?));
        }
        let expression = self.assignment_expression()?;
        Ok(OmpInitializerValue::Expression(self.finish(expression)))
    }

    fn braced_initializer(&mut self) -> Result<OmpBracedInitializer, ParseError> {
        self.nested(|parser| {
            parser.expect(&TokenKind::LeftBrace)?;
            let mut elements = Vec::new();
            while !parser.at(&TokenKind::RightBrace) {
                elements.push(parser.initializer_value()?);
                if !parser.eat(&TokenKind::Comma) {
                    break;
                }
            }
            parser.expect(&TokenKind::RightBrace)?;
            Ok(OmpBracedInitializer::new(elements))
        })
    }

    fn finish(&self, expression: Expr) -> Expression {
        Expression::from_ast(expression, self.profile())
    }
}

fn fortran_intrinsic(keyword: Keyword) -> Option<OmpFortranReductionIntrinsic> {
    Some(match keyword {
        Keyword::Max => OmpFortranReductionIntrinsic::Max,
        Keyword::Min => OmpFortranReductionIntrinsic::Min,
        Keyword::Iand => OmpFortranReductionIntrinsic::Iand,
        Keyword::Ior => OmpFortranReductionIntrinsic::Ior,
        Keyword::Ieor => OmpFortranReductionIntrinsic::Ieor,
        _ => return None,
    })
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
    use crate::ast::RoupDirective;

    #[test]
    fn parses_declare_reduction_parameter_payload() {
        let config = ParserConfig::c();
        let ast = crate::parser::openmp::parser()
            .parse_ast(
                "#pragma omp declare reduction(min : struct point : minproc(&omp_out, &omp_in)) initializer(omp_priv = init(1, 2))",
                &config,
            )
            .expect("declare reduction should parse");
        let RoupDirective::OpenMp(directive) = ast else {
            panic!("expected OpenMP directive");
        };
        let Some(OmpDirectiveParameter::DeclareReduction(parsed)) = directive.parameter() else {
            panic!("expected typed declare-reduction parameter");
        };
        assert_eq!(parsed.identifier().to_string(), "min");
        assert_eq!(
            parsed
                .type_names()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            vec!["struct point"]
        );
        assert_eq!(parsed.combiner().to_string(), "minproc(&omp_out, &omp_in)");
        assert_eq!(
            parsed.initializer().map(ToString::to_string),
            Some("omp_priv = init(1, 2)".to_string())
        );
    }

    #[test]
    fn declare_reduction_keeps_a_typed_c_braced_initializer() {
        let ast = crate::parser::openmp::parser()
            .parse_ast(
                "#pragma omp declare reduction(min : struct point : minproc(&omp_out, &omp_in)) initializer(omp_priv = { 1, 2 })",
                &ParserConfig::c(),
            )
            .expect("standard C braced initializer should parse");
        let RoupDirective::OpenMp(directive) = ast else {
            panic!("expected OpenMP directive");
        };
        let Some(OmpDirectiveParameter::DeclareReduction(parsed)) = directive.parameter() else {
            panic!("expected typed declare-reduction parameter");
        };
        assert!(matches!(
            parsed.initializer(),
            Some(OmpReductionInitializer::CAssignment(OmpInitializerValue::Braced(
                initializer
            ))) if initializer.elements().len() == 2
        ));
    }
}
