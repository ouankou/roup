//! Which constructs an OpenMP directive consists of, and which clauses it
//! permits.
//!
//! The tables follow the directives' sections of the OpenMP 6.0 specification.
//! They hold only leaf directives: section 19.2 derives the rules for compound
//! directives from them.  In which version a clause became valid is a separate
//! question, answered by [`crate::feature_availability`].

use crate::ast::{OmpClauseKind, OmpDirectiveKind};
use OmpClauseKind as C;
use OmpDirectiveKind as D;

/// The leaf directives of a compound directive, from the outermost to the
/// innermost one.
const fn leaves_of_compound(directive: D) -> Option<&'static [D]> {
    Some(match directive {
        D::DistributeParallelDo => &[D::Distribute, D::Parallel, D::Do],
        D::DistributeParallelDoSimd => &[D::Distribute, D::Parallel, D::Do, D::Simd],
        D::DistributeParallelFor => &[D::Distribute, D::Parallel, D::For],
        D::DistributeParallelForSimd => &[D::Distribute, D::Parallel, D::For, D::Simd],
        D::DistributeSimd => &[D::Distribute, D::Simd],
        D::DoSimd => &[D::Do, D::Simd],
        D::ForSimd => &[D::For, D::Simd],
        D::MaskedTaskloop => &[D::Masked, D::Taskloop],
        D::MaskedTaskloopSimd => &[D::Masked, D::Taskloop, D::Simd],
        D::MasterTaskloop => &[D::Master, D::Taskloop],
        D::MasterTaskloopSimd => &[D::Master, D::Taskloop, D::Simd],
        D::ParallelDo => &[D::Parallel, D::Do],
        D::ParallelDoSimd => &[D::Parallel, D::Do, D::Simd],
        D::ParallelFor => &[D::Parallel, D::For],
        D::ParallelForSimd => &[D::Parallel, D::For, D::Simd],
        D::ParallelLoop => &[D::Parallel, D::Loop],
        D::ParallelMasked => &[D::Parallel, D::Masked],
        D::ParallelMaskedTaskloop => &[D::Parallel, D::Masked, D::Taskloop],
        D::ParallelMaskedTaskloopSimd => &[D::Parallel, D::Masked, D::Taskloop, D::Simd],
        D::ParallelMaster => &[D::Parallel, D::Master],
        D::ParallelMasterTaskloop => &[D::Parallel, D::Master, D::Taskloop],
        D::ParallelMasterTaskloopSimd => &[D::Parallel, D::Master, D::Taskloop, D::Simd],
        D::ParallelSections => &[D::Parallel, D::Sections],
        D::ParallelSingle => &[D::Parallel, D::Single],
        D::ParallelWorkshare => &[D::Parallel, D::Workshare],
        D::TargetLoop => &[D::Target, D::Loop],
        D::TargetParallel => &[D::Target, D::Parallel],
        D::TargetParallelDo => &[D::Target, D::Parallel, D::Do],
        D::TargetParallelDoSimd => &[D::Target, D::Parallel, D::Do, D::Simd],
        D::TargetParallelFor => &[D::Target, D::Parallel, D::For],
        D::TargetParallelForSimd => &[D::Target, D::Parallel, D::For, D::Simd],
        D::TargetParallelLoop => &[D::Target, D::Parallel, D::Loop],
        D::TargetSimd => &[D::Target, D::Simd],
        D::TargetTeams => &[D::Target, D::Teams],
        D::TargetTeamsDistribute => &[D::Target, D::Teams, D::Distribute],
        D::TargetTeamsDistributeParallelDo => {
            &[D::Target, D::Teams, D::Distribute, D::Parallel, D::Do]
        }
        D::TargetTeamsDistributeParallelDoSimd => &[
            D::Target,
            D::Teams,
            D::Distribute,
            D::Parallel,
            D::Do,
            D::Simd,
        ],
        D::TargetTeamsDistributeParallelFor => {
            &[D::Target, D::Teams, D::Distribute, D::Parallel, D::For]
        }
        D::TargetTeamsDistributeParallelForSimd => &[
            D::Target,
            D::Teams,
            D::Distribute,
            D::Parallel,
            D::For,
            D::Simd,
        ],
        D::TargetTeamsDistributeSimd => &[D::Target, D::Teams, D::Distribute, D::Simd],
        D::TargetTeamsLoop => &[D::Target, D::Teams, D::Loop],
        D::TargetTeamsWorkdistribute => &[D::Target, D::Teams, D::Workdistribute],
        D::TaskloopSimd => &[D::Taskloop, D::Simd],
        D::TeamsDistribute => &[D::Teams, D::Distribute],
        D::TeamsDistributeParallelDo => &[D::Teams, D::Distribute, D::Parallel, D::Do],
        D::TeamsDistributeParallelDoSimd => &[D::Teams, D::Distribute, D::Parallel, D::Do, D::Simd],
        D::TeamsDistributeParallelFor => &[D::Teams, D::Distribute, D::Parallel, D::For],
        D::TeamsDistributeParallelForSimd => {
            &[D::Teams, D::Distribute, D::Parallel, D::For, D::Simd]
        }
        D::TeamsDistributeSimd => &[D::Teams, D::Distribute, D::Simd],
        D::TeamsLoop => &[D::Teams, D::Loop],
        D::TeamsWorkdistribute => &[D::Teams, D::Workdistribute],
        _ => return None,
    })
}

/// The directive that a paired end directive belongs to.
pub(crate) const fn ended_directive(directive: D) -> Option<D> {
    Some(match directive {
        D::EndAssume => D::Assume,
        D::EndAssumes => D::BeginAssumes,
        D::EndAllocators => D::Allocators,
        D::EndDeclareTarget => D::BeginDeclareTarget,
        D::EndDeclareVariant => D::BeginDeclareVariant,
        D::EndDispatch => D::Dispatch,
        D::EndParallel => D::Parallel,
        D::EndDo => D::Do,
        D::EndSimd => D::Simd,
        D::EndSections => D::Sections,
        D::EndSingle => D::Single,
        D::EndWorkshare => D::Workshare,
        D::EndOrdered => D::Ordered,
        D::EndLoop => D::Loop,
        D::EndDistribute => D::Distribute,
        D::EndTeams => D::Teams,
        D::EndTaskloop => D::Taskloop,
        D::EndTask => D::Task,
        D::EndTaskgroup => D::Taskgroup,
        D::EndMaster => D::Master,
        D::EndMasked => D::Masked,
        D::EndUnroll => D::Unroll,
        D::EndFuse => D::Fuse,
        D::EndInterchange => D::Interchange,
        D::EndReverse => D::Reverse,
        D::EndSplit => D::Split,
        D::EndStripe => D::Stripe,
        D::EndTaskgraph => D::Taskgraph,
        D::EndTeamsWorkdistribute => D::TeamsWorkdistribute,
        D::EndWorkdistribute => D::Workdistribute,
        D::EndCritical => D::Critical,
        D::EndAtomic => D::Atomic,
        D::EndParallelDo => D::ParallelDo,
        D::EndParallelSections => D::ParallelSections,
        D::EndParallelWorkshare => D::ParallelWorkshare,
        D::EndParallelMaster => D::ParallelMaster,
        D::EndParallelSingle => D::ParallelSingle,
        D::EndParallelMasterTaskloop => D::ParallelMasterTaskloop,
        D::EndParallelMasterTaskloopSimd => D::ParallelMasterTaskloopSimd,
        D::EndDoSimd => D::DoSimd,
        D::EndParallelDoSimd => D::ParallelDoSimd,
        D::EndDistributeSimd => D::DistributeSimd,
        D::EndDistributeParallelDo => D::DistributeParallelDo,
        D::EndDistributeParallelDoSimd => D::DistributeParallelDoSimd,
        D::EndTargetParallel => D::TargetParallel,
        D::EndTargetParallelDo => D::TargetParallelDo,
        D::EndTargetParallelDoSimd => D::TargetParallelDoSimd,
        D::EndTargetParallelLoop => D::TargetParallelLoop,
        D::EndTargetSimd => D::TargetSimd,
        D::EndTargetTeams => D::TargetTeams,
        D::EndTargetTeamsDistribute => D::TargetTeamsDistribute,
        D::EndTargetTeamsDistributeParallelDo => D::TargetTeamsDistributeParallelDo,
        D::EndTargetTeamsDistributeParallelDoSimd => D::TargetTeamsDistributeParallelDoSimd,
        D::EndTargetTeamsDistributeSimd => D::TargetTeamsDistributeSimd,
        D::EndTargetTeamsLoop => D::TargetTeamsLoop,
        D::EndTargetTeamsWorkdistribute => D::TargetTeamsWorkdistribute,
        D::EndTeamsDistribute => D::TeamsDistribute,
        D::EndTeamsDistributeParallelDo => D::TeamsDistributeParallelDo,
        D::EndTeamsDistributeParallelDoSimd => D::TeamsDistributeParallelDoSimd,
        D::EndTeamsDistributeSimd => D::TeamsDistributeSimd,
        D::EndTeamsLoop => D::TeamsLoop,
        D::EndTaskloopSimd => D::TaskloopSimd,
        D::EndMasterTaskloop => D::MasterTaskloop,
        D::EndMasterTaskloopSimd => D::MasterTaskloopSimd,
        D::EndMaskedTaskloop => D::MaskedTaskloop,
        D::EndMaskedTaskloopSimd => D::MaskedTaskloopSimd,
        D::EndParallelMasked => D::ParallelMasked,
        D::EndParallelMaskedTaskloop => D::ParallelMaskedTaskloop,
        D::EndParallelMaskedTaskloopSimd => D::ParallelMaskedTaskloopSimd,
        D::EndParallelLoop => D::ParallelLoop,
        D::EndTargetLoop => D::TargetLoop,
        D::EndTile => D::Tile,
        D::EndMetadirective => D::BeginMetadirective,
        D::EndScope => D::Scope,
        D::EndTarget => D::Target,
        D::EndTargetData => D::TargetData,
        _ => return None,
    })
}

/// The paired end directive of a directive.
pub(crate) fn paired_end_directive(directive: D) -> Option<D> {
    D::ALL
        .iter()
        .copied()
        .find(|end| ended_directive(*end) == Some(directive))
}

/// Whether one of the directive's leaf directives is in `leaves`.  A directive
/// that isn't a compound directive is its own leaf.
pub(crate) fn has_leaf(directive: D, leaves: &[D]) -> bool {
    match leaves_of_compound(directive) {
        Some(constituents) => constituents.iter().any(|leaf| leaves.contains(leaf)),
        None => leaves.contains(&directive),
    }
}

/// Whether the directive is associated with a loop nest whose iterations it
/// distributes among threads, teams, tasks or SIMD lanes.
pub(crate) fn is_loop_nest_associated(directive: D) -> bool {
    has_leaf(
        directive,
        &[D::Distribute, D::Do, D::For, D::Loop, D::Simd, D::Taskloop],
    )
}

/// Whether `constituent` is the directive itself or one of its constituents,
/// which may be compound directives themselves.  An end directive has the
/// constituents of the directive that it ends.
pub(crate) fn is_constituent(directive: D, constituent: D) -> bool {
    let directive = ended_directive(directive).unwrap_or(directive);
    if directive == constituent {
        return true;
    }
    let Some(leaves) = leaves_of_compound(directive) else {
        return false;
    };
    match leaves_of_compound(constituent) {
        Some(part) => leaves.windows(part.len()).any(|window| window == part),
        None => leaves.contains(&constituent),
    }
}

/// Whether a directive permits a clause.
///
/// "A clause that appears on a compound construct must apply to at least one of
/// the leaf constructs" (section 19.2), and "if `distribute` is a
/// constituent-directive name, […] the `ordered` clause must not be specified"
/// (section 19.3).  Paired end directives permit the clauses with the
/// end-clause property that the ended directive permits (section 5.1).
pub(crate) fn permits_clause(directive: D, clause: C) -> bool {
    if let Some(ended) = ended_directive(directive) {
        return matches!(clause, C::Copyprivate | C::Nowait) && permits_clause(ended, clause);
    }
    match leaves_of_compound(directive) {
        Some(leaves) => {
            leaves
                .iter()
                .any(|leaf| clauses_of_leaf(*leaf).contains(&clause))
                && !(clause == C::Ordered && leaves.contains(&D::Distribute))
        }
        None => clauses_of_leaf(directive).contains(&clause),
    }
}

/// The clauses that the section of a directive lists.
const fn clauses_of_leaf(directive: D) -> &'static [C] {
    match directive {
        D::Allocate => &[C::Align, C::Allocator],
        D::Allocators => &[C::Allocate],
        D::Assume | D::Assumes | D::BeginAssumes => &[
            C::Absent,
            C::Contains,
            C::Holds,
            C::NoOpenmp,
            C::NoOpenmpConstructs,
            C::NoOpenmpRoutines,
            C::NoParallelism,
        ],
        D::Atomic => &[
            C::AcqRel,
            C::Acquire,
            C::Capture,
            C::Compare,
            C::Fail,
            C::Hint,
            C::Memscope,
            C::Read,
            C::Relaxed,
            C::Release,
            C::SeqCst,
            C::Update,
            C::Weak,
            C::Write,
        ],
        D::BeginDeclareTarget => &[C::DeviceType, C::Indirect],
        D::BeginDeclareVariant => &[C::Match],
        D::Cancel => &[C::Do, C::For, C::If, C::Parallel, C::Sections, C::Taskgroup],
        D::CancellationPoint => &[C::Do, C::For, C::Parallel, C::Sections, C::Taskgroup],
        D::Critical => &[C::Hint],
        D::DeclareInduction => &[C::Collector, C::Inductor],
        D::DeclareMapper => &[C::Map],
        D::DeclareReduction => &[C::Combiner, C::Initializer],
        D::DeclareSimd => &[
            C::Aligned,
            C::Inbranch,
            C::Linear,
            C::Notinbranch,
            C::Simdlen,
            C::Uniform,
        ],
        D::DeclareTarget => &[C::DeviceType, C::Enter, C::Indirect, C::Link, C::Local],
        D::DeclareVariant => &[C::AdjustArgs, C::AppendArgs, C::Match],
        D::Depobj => &[C::Depend, C::DepobjUpdate, C::Destroy, C::Init],
        D::Dispatch => &[
            C::Depend,
            C::Device,
            C::HasDeviceAddr,
            C::Interop,
            C::IsDevicePtr,
            C::Nocontext,
            C::Novariants,
            C::Nowait,
        ],
        D::Distribute => &[
            C::Allocate,
            C::Collapse,
            C::DistSchedule,
            C::Firstprivate,
            C::Induction,
            C::Lastprivate,
            C::Order,
            C::Private,
        ],
        D::Do | D::For => &[
            C::Allocate,
            C::Collapse,
            C::Firstprivate,
            C::Induction,
            C::Lastprivate,
            C::Linear,
            C::Nowait,
            C::Order,
            C::Ordered,
            C::Private,
            C::Reduction,
            C::Schedule,
        ],
        D::Error => &[C::At, C::Message, C::Severity],
        D::Flush => &[
            C::AcqRel,
            C::Acquire,
            C::Memscope,
            C::Relaxed,
            C::Release,
            C::SeqCst,
        ],
        D::Fuse => &[C::Apply, C::Looprange],
        D::Groupprivate => &[C::DeviceType],
        D::Interchange => &[C::Apply, C::Permutation],
        D::Interop => &[C::Depend, C::Destroy, C::Device, C::Init, C::Nowait, C::Use],
        D::Loop => &[
            C::Bind,
            C::Collapse,
            C::Lastprivate,
            C::Order,
            C::Private,
            C::Reduction,
        ],
        D::Reverse | D::Nothing => &[C::Apply],
        D::Masked => &[C::Filter],
        D::Metadirective | D::BeginMetadirective => &[C::Otherwise, C::When],
        D::Ordered => &[C::Doacross, C::Simd, C::Threads],
        D::Parallel => &[
            C::Allocate,
            C::CopyIn,
            C::Default,
            C::Firstprivate,
            C::If,
            C::Message,
            C::NumThreads,
            C::Private,
            C::ProcBind,
            C::Reduction,
            C::Safesync,
            C::Severity,
            C::Shared,
        ],
        D::Requires => &[
            C::AtomicDefaultMemOrder,
            C::DeviceSafesync,
            C::DynamicAllocators,
            C::ExtImplementationDefinedRequirement,
            C::ReverseOffload,
            C::SelfMaps,
            C::UnifiedAddress,
            C::UnifiedSharedMemory,
        ],
        D::Scope => &[
            C::Allocate,
            C::Firstprivate,
            C::Nowait,
            C::Private,
            C::Reduction,
        ],
        D::Scan => &[C::Exclusive, C::Inclusive, C::InitComplete],
        D::Sections => &[
            C::Allocate,
            C::Firstprivate,
            C::Lastprivate,
            C::Nowait,
            C::Private,
            C::Reduction,
        ],
        D::Simd => &[
            C::Aligned,
            C::Collapse,
            C::If,
            C::Induction,
            C::Lastprivate,
            C::Linear,
            C::Nontemporal,
            C::Order,
            C::Private,
            C::Reduction,
            C::Safelen,
            C::Simdlen,
        ],
        D::Single => &[
            C::Allocate,
            C::Copyprivate,
            C::Firstprivate,
            C::Nowait,
            C::Private,
        ],
        D::Split => &[C::Apply, C::Counts],
        D::Stripe | D::Tile => &[C::Apply, C::Sizes],
        D::Target => &[
            C::Allocate,
            C::Default,
            C::Defaultmap,
            C::Depend,
            C::Device,
            C::DeviceType,
            C::Firstprivate,
            C::HasDeviceAddr,
            C::If,
            C::InReduction,
            C::IsDevicePtr,
            C::Map,
            C::Nowait,
            C::Priority,
            C::Private,
            C::Replayable,
            C::ThreadLimit,
            C::UsesAllocators,
        ],
        D::TargetData => &[
            C::Affinity,
            C::Allocate,
            C::Default,
            C::Depend,
            C::Detach,
            C::Device,
            C::Firstprivate,
            C::If,
            C::InReduction,
            C::Map,
            C::Mergeable,
            C::Nogroup,
            C::Nowait,
            C::Priority,
            C::Private,
            C::Shared,
            C::Transparent,
            C::UseDeviceAddr,
            C::UseDevicePtr,
        ],
        D::TargetEnterData | D::TargetExitData => &[
            C::Depend,
            C::Device,
            C::If,
            C::Map,
            C::Nowait,
            C::Priority,
            C::Replayable,
        ],
        D::TargetUpdate => &[
            C::Depend,
            C::Device,
            C::From,
            C::If,
            C::Nowait,
            C::Priority,
            C::Replayable,
            C::To,
        ],
        D::Task => &[
            C::Affinity,
            C::Allocate,
            C::Default,
            C::Depend,
            C::Detach,
            C::Final,
            C::Firstprivate,
            C::If,
            C::InReduction,
            C::Mergeable,
            C::Priority,
            C::Private,
            C::Replayable,
            C::Shared,
            C::Threadset,
            C::Transparent,
            C::Untied,
        ],
        D::TaskIteration => &[C::Affinity, C::Depend, C::If],
        D::Taskgroup => &[C::Allocate, C::TaskReduction],
        // The section on `priority` names this directive, too.
        D::Taskgraph => &[C::GraphId, C::GraphReset, C::If, C::Nogroup, C::Priority],
        D::Taskloop => &[
            C::Allocate,
            C::Collapse,
            C::Default,
            C::Final,
            C::Firstprivate,
            C::Grainsize,
            C::If,
            C::InReduction,
            C::Induction,
            C::Lastprivate,
            C::Mergeable,
            C::Nogroup,
            C::NumTasks,
            C::Priority,
            C::Private,
            C::Reduction,
            C::Replayable,
            C::Shared,
            C::Threadset,
            C::Transparent,
            C::Untied,
        ],
        D::Taskwait => &[C::Depend, C::Nowait, C::Replayable],
        D::Teams => &[
            C::Allocate,
            C::Default,
            C::Firstprivate,
            C::If,
            C::NumTeams,
            C::Private,
            C::Reduction,
            C::Shared,
            C::ThreadLimit,
        ],
        D::Unroll => &[C::Apply, C::Full, C::Partial],
        D::Workshare => &[C::Nowait],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::availability::openmp_directive_availability;
    use crate::version::HostLanguage;

    fn generates_parallelism(leaf: D) -> bool {
        matches!(
            leaf,
            D::Parallel | D::Simd | D::Target | D::Task | D::Taskloop | D::Teams
        )
    }

    /// `master` is the former name of `masked`.
    fn selects_threads(leaf: D) -> bool {
        matches!(leaf, D::Masked | D::Master | D::Single)
    }

    fn is_partitioned(leaf: D) -> bool {
        matches!(
            leaf,
            D::Distribute
                | D::Do
                | D::For
                | D::Loop
                | D::Sections
                | D::Single
                | D::Workdistribute
                | D::Workshare
        )
    }

    fn is_composite(name: &[D]) -> bool {
        match name {
            [D::Distribute | D::Do | D::For | D::Taskloop, D::Simd] => true,
            [D::Distribute, D::Parallel, D::Do | D::For, rest @ ..] => {
                matches!(rest, [] | [D::Simd])
            }
            _ => false,
        }
    }

    /// The grammar of section 19.1 and its restrictions on nesting
    fn is_compound(name: &[D]) -> bool {
        if is_composite(name) {
            return true;
        }
        let [first, rest @ ..] = name else {
            return false;
        };
        let names_directive = match rest {
            [] => false,
            [last] => {
                generates_parallelism(*last) || selects_threads(*last) || is_partitioned(*last)
            }
            rest => is_compound(rest),
        };
        let needs_team = rest.first().is_some_and(|leaf| {
            selects_threads(*leaf) || matches!(leaf, D::Do | D::For | D::Sections | D::Workshare)
        });
        names_directive
            && (generates_parallelism(*first) || selects_threads(*first))
            && (*first == D::Parallel || !needs_team)
    }

    #[test]
    fn compound_directives_follow_the_grammar() {
        for directive in D::ALL {
            if let Some(leaves) = leaves_of_compound(*directive) {
                assert!(is_compound(leaves), "{:?}", directive.as_str());
            }
        }
        assert!(!is_compound(&[D::Loop, D::Simd]));
        assert!(!is_compound(&[D::Distribute, D::Parallel, D::Loop]));
        assert!(!is_compound(&[D::Target, D::For]));
    }

    #[test]
    fn every_directive_with_a_block_has_an_end_directive_in_fortran() {
        for directive in D::ALL {
            let has_block = leaves_of_compound(*directive).is_some()
                || matches!(
                    directive,
                    D::Allocators
                        | D::Assume
                        | D::Atomic
                        | D::Critical
                        | D::Dispatch
                        | D::Distribute
                        | D::Do
                        | D::Fuse
                        | D::Interchange
                        | D::Loop
                        | D::Masked
                        | D::Master
                        | D::Ordered
                        | D::Parallel
                        | D::Reverse
                        | D::Scope
                        | D::Sections
                        | D::Simd
                        | D::Single
                        | D::Split
                        | D::Stripe
                        | D::Target
                        | D::TargetData
                        | D::Task
                        | D::Taskgraph
                        | D::Taskgroup
                        | D::Taskloop
                        | D::Teams
                        | D::Tile
                        | D::Unroll
                        | D::Workdistribute
                        | D::Workshare
                );
            let availability = openmp_directive_availability(*directive);
            if has_block && availability.languages().supports(HostLanguage::Fortran) {
                let end = paired_end_directive(*directive);
                assert!(end.is_some(), "{:?}", directive.as_str());
            }
        }
    }
}
