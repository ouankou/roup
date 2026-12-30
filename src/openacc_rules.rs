//! Which clauses and arguments of an OpenACC directive can't be combined.
//!
//! These are the restrictions that apply in every version that has the clauses.
//! Versions 2.5, 3.0 and 3.3 added others, such as the one that a loop with
//! `seq` has no `gang` clause. Directives that an older version allowed remain
//! valid here.

use crate::ast::{
    AccClause, AccClauseKind, AccClausePayload, AccDataModifier, AccDirective, AccDirectiveKind,
    AccGangArgument, AccVectorClause, AccWorkerClause,
};
use crate::diagnostic::{Diagnostic, DiagnosticCode};
use crate::ir::Expression;
use crate::source::Span;
use crate::validation::{IntegerEvaluation, obvious_integer_evaluation};
use AccClauseKind as C;
use AccDirectiveKind as D;

type Validity = Result<(), Diagnostic>;

pub(crate) fn validate(directive: &AccDirective) -> Validity {
    let kind = directive.kind();
    if kind == D::Set {
        require_different_clauses(directive)?;
    }
    if !has_structured_data(kind) {
        require_structured_data(directive)?;
    }
    for clauses in effective_clauses(directive) {
        if kind == D::Routine {
            require_one_level_of_parallelism(&clauses)?;
        }
        if is_loop(kind) {
            validate_loop(&clauses)?;
        }
        validate_compute_construct(kind, &clauses)?;
    }
    Ok(())
}

fn error<T>(
    code: DiagnosticCode,
    span: Span,
    message: impl Into<Box<str>>,
) -> Result<T, Diagnostic> {
    Err(Diagnostic::new(code, span, message))
}

/// The second clause of these kinds
pub(crate) fn second_clause<'a>(
    clauses: impl IntoIterator<Item = &'a AccClause>,
    kinds: &[AccClauseKind],
) -> Option<&'a AccClause> {
    clauses
        .into_iter()
        .filter(|clause| kinds.contains(&clause.kind()))
        .nth(1)
}

fn has_clause(clauses: &[&AccClause], kind: AccClauseKind) -> bool {
    clauses.iter().any(|clause| clause.kind() == kind)
}

const fn is_loop(directive: AccDirectiveKind) -> bool {
    matches!(
        directive,
        D::Loop | D::ParallelLoop | D::KernelsLoop | D::SerialLoop
    )
}

/// Whether the directive's data clauses belong to a region of the program
const fn has_structured_data(directive: AccDirectiveKind) -> bool {
    matches!(
        directive,
        D::Data
            | D::Parallel
            | D::ParallelLoop
            | D::Kernels
            | D::KernelsLoop
            | D::Serial
            | D::SerialLoop
    )
}

/// The clauses that apply together: those in front of the first `device_type`
/// clause, and for each `device_type` clause the ones behind it. The latter
/// replace the former ones of the same kind.
fn effective_clauses(directive: &AccDirective) -> Vec<Vec<&AccClause>> {
    let mut segments = directive
        .clauses()
        .split(|clause| clause.kind() == C::DeviceType)
        .map(|segment| segment.iter().collect::<Vec<_>>());
    let defaults = segments.next().unwrap_or_default();
    let specific = segments
        .map(|segment| {
            defaults
                .iter()
                .copied()
                .filter(|default| !has_clause(&segment, default.kind()))
                .chain(segment.iter().copied())
                .collect()
        })
        .collect::<Vec<_>>();
    std::iter::once(defaults.clone()).chain(specific).collect()
}

fn require_different_clauses(directive: &AccDirective) -> Validity {
    for clause in directive.clauses() {
        if let Some(repeated) = second_clause(directive.clauses(), &[clause.kind()]) {
            return error(
                DiagnosticCode::DuplicateClause,
                repeated.span(),
                format!(
                    "OpenACC permits at most one {} clause on set",
                    clause.kind().as_str()
                ),
            );
        }
    }
    Ok(())
}

/// Refuses modifiers that only structured data and compute constructs have.
fn require_structured_data(directive: &AccDirective) -> Validity {
    for clause in directive.clauses() {
        let (modifiers, is_copyout) = match clause.payload() {
            AccClausePayload::Copy(copy) => (copy.modifiers(), clause.kind() == C::CopyOut),
            AccClausePayload::Create(create) => (create.modifiers(), false),
            _ => continue,
        };
        let modifier = if modifiers.contains(&AccDataModifier::Capture) {
            "capture"
        } else if is_copyout && modifiers.contains(&AccDataModifier::Zero) {
            "zero"
        } else {
            continue;
        };
        return error(
            DiagnosticCode::InvalidModifier,
            clause.span(),
            format!(
                "OpenACC permits the {modifier} modifier of {} only on structured data and compute constructs",
                clause.kind().as_str()
            ),
        );
    }
    Ok(())
}

fn require_one_level_of_parallelism(clauses: &[&AccClause]) -> Validity {
    let kinds = [C::Gang, C::Worker, C::Vector, C::Seq];
    match second_clause(clauses.iter().copied(), &kinds) {
        Some(other) => error(
            DiagnosticCode::ConflictingClauses,
            other.span(),
            "OpenACC routine permits only one of gang, worker, vector, or seq per device type",
        ),
        None => Ok(()),
    }
}

fn validate_loop(clauses: &[&AccClause]) -> Validity {
    let distributed = clauses.iter().find(|clause| {
        gang_arguments(clause)
            .iter()
            .any(|argument| matches!(argument, AccGangArgument::Dim(dim) if is_above_one(dim)))
    });
    if let Some(gang) = distributed
        && has_clause(clauses, C::Reduction)
    {
        return error(
            DiagnosticCode::ConflictingClauses,
            gang.span(),
            "OpenACC permits no reduction on a loop over the second or third dimension of gangs",
        );
    }
    Ok(())
}

fn gang_arguments(clause: &AccClause) -> &[AccGangArgument] {
    match clause.payload() {
        AccClausePayload::Gang(gang) => gang.arguments(),
        _ => &[],
    }
}

fn is_above_one(expression: &Expression) -> bool {
    matches!(
        obvious_integer_evaluation(expression),
        Some(IntegerEvaluation::NonNegative(value)) if value > 1
    )
}

/// The clause of the compute construct that has the number of gangs, workers,
/// or vector lanes, if the clause of the loop has such a number, too
fn number_clause(clause: &AccClause) -> Option<AccClauseKind> {
    match clause.payload() {
        AccClausePayload::Gang(gang) => gang
            .arguments()
            .iter()
            .any(|argument| {
                matches!(
                    argument,
                    AccGangArgument::Positional(_) | AccGangArgument::Num(_)
                )
            })
            .then_some(C::NumGangs),
        AccClausePayload::Worker(AccWorkerClause::Num(_) | AccWorkerClause::Expression(_)) => {
            Some(C::NumWorkers)
        }
        AccClausePayload::Vector(AccVectorClause::Length(_) | AccVectorClause::Expression(_)) => {
            Some(C::VectorLength)
        }
        _ => None,
    }
}

fn validate_compute_construct(directive: AccDirectiveKind, clauses: &[&AccClause]) -> Validity {
    for clause in clauses {
        let name = clause.kind().as_str();
        let number = number_clause(clause);
        match directive {
            D::ParallelLoop | D::SerialLoop if number.is_some() => {
                return error(
                    DiagnosticCode::InvalidClause,
                    clause.span(),
                    format!(
                        "OpenACC permits no number in the {name} clause of {}",
                        directive.as_str()
                    ),
                );
            }
            D::KernelsLoop => {
                if let Some(number) = number.filter(|number| has_clause(clauses, *number)) {
                    return error(
                        DiagnosticCode::ConflictingClauses,
                        clause.span(),
                        format!(
                            "OpenACC permits a number in the {name} clause only without {}",
                            number.as_str()
                        ),
                    );
                }
                let has_dimension = gang_arguments(clause)
                    .iter()
                    .any(|argument| matches!(argument, AccGangArgument::Dim(_)));
                if has_dimension {
                    return error(
                        DiagnosticCode::InvalidClause,
                        clause.span(),
                        "OpenACC permits no dimension in the gang clause of kernels loop",
                    );
                }
            }
            _ => {}
        }
    }

    // The reduction of "parallel loop" belongs to the loop.
    let reduces_gangs = match directive {
        D::Parallel => has_clause(clauses, C::Reduction),
        D::ParallelLoop => has_clause(clauses, C::Reduction) && has_clause(clauses, C::Gang),
        _ => false,
    };
    let dimensions = clauses.iter().find(
        |clause| matches!(clause.payload(), AccClausePayload::NumGangs(numbers) if numbers.len() > 1),
    );
    match dimensions {
        Some(dimensions) if reduces_gangs => error(
            DiagnosticCode::ConflictingClauses,
            dimensions.span(),
            "OpenACC permits no reduction with several dimensions of gangs",
        ),
        _ => Ok(()),
    }
}
