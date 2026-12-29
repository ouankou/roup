//! What can be wrong with a clause whose syntax is right.

/// Why the argument of a clause has no meaning although its syntax is right
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClauseError {
    NotInRange(IntegerRange),
    NotString,
    /// `permutation` needs each position of two or more loops once.
    NotPermutation,
    /// `counts` needs `omp_fill` exactly once.
    NotOneFill,
    RepeatedModifier,
    ConflictingModifiers,
    LowerBoundAboveUpperBound,
    /// `schedule(auto)` and `schedule(runtime)` choose the chunks themselves.
    ChunkWithoutUse,
    RepeatedMapType,
    RepeatedClause,
    RepeatedTrait,
    RepeatedProperty,
    MisplacedAllMemory,
    SectionOfDependObject,
    /// An interoperability object needs `target` or `targetsync`.
    NoInteropType,
    /// Attributes in `prefer_type` start with `ompx_` and have no comma.
    NotPreferenceAttribute,
    /// `induction` needs a step.
    NoStep,
    /// Only the program's own allocators have traits and a memory space.
    TraitsOfPredefinedAllocator,
    /// `declare reduction` needs a combiner.
    NoCombiner,
    /// The construct that a clause names does not permit the clause.
    NotOnConstruct,
}

/// The integers that a clause accepts
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntegerRange {
    All,
    NonNegative,
    Positive,
    PowerOfTwo,
}

impl std::fmt::Display for ClauseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotInRange(IntegerRange::All) => "expected an integer",
            Self::NotInRange(IntegerRange::NonNegative) => {
                "expected an integer that is not negative"
            }
            Self::NotInRange(IntegerRange::Positive) => "expected a positive integer",
            Self::NotInRange(IntegerRange::PowerOfTwo) => "expected a power of two",
            Self::NotString => "expected a string",
            Self::NotPermutation => "expected each position of two or more loops once",
            Self::NotOneFill => "expected `omp_fill` exactly once",
            Self::RepeatedModifier => "a modifier is repeated",
            Self::ConflictingModifiers => "the modifiers contradict each other",
            Self::LowerBoundAboveUpperBound => "the lower bound is above the upper bound",
            Self::ChunkWithoutUse => "this kind of schedule has no chunk size",
            Self::RepeatedMapType => "a clause has only one map type",
            Self::RepeatedClause => "the clause is repeated",
            Self::RepeatedTrait => "a trait is repeated",
            Self::RepeatedProperty => "a trait has a property twice",
            Self::MisplacedAllMemory => {
                "`omp_all_memory` is only allowed in `depend` clauses with `out` or `inout`"
            }
            Self::SectionOfDependObject => "a depend object cannot be an array section",
            Self::NoInteropType => "expected `target` or `targetsync`",
            Self::NotPreferenceAttribute => {
                "expected a string that starts with `ompx_` and has no comma"
            }
            Self::NoStep => "expected `step(…)`",
            Self::TraitsOfPredefinedAllocator => {
                "a predefined allocator has its traits and memory space already"
            }
            Self::NoCombiner => "a reduction needs a combiner",
            Self::NotOnConstruct => "the named construct does not permit the clause",
        })
    }
}
