//! Typed directive data shared by the OpenMP and OpenACC parsers.
#![forbid(unsafe_code)]

// Re-export main types
pub use crate::ast::{
    OmpSelector, OmpSelectorConstruct, OmpSelectorDeviceTrait, OmpSelectorEntry,
    OmpSelectorExtensionCall, OmpSelectorExtensionProperty, OmpSelectorExtensionTrait,
    OmpSelectorImplementationTrait, OmpSelectorImplementationTraitKind, OmpSelectorNameListKind,
    OmpSelectorNameListTrait, OmpSelectorRequirement, OmpSelectorTraitValue,
};
pub use clause::{
    AdjustArgsModifier, AllocateSourceSyntax, AtKind, AtomicOp, BindModifier, ClauseItem,
    DefaultKind, DefaultmapBehavior, DefaultmapCategory, DependIterator, DependType,
    DepobjUpdateDependence, DeviceModifier, DeviceType, DoacrossType, ExtendedAtomicKind,
    FirstprivateModifier, GrainsizeModifier, LastprivateModifier, LinearModifier,
    LinearSourceSyntax, MapModifier, MapRefKind, MapType, MapTypeSpelling, MemoryOrder,
    MemscopeKind, NumTasksModifier, OmpAllocator, OmpAppendOperation, OmpApplyLoopKind,
    OmpApplyLoopModifier, OmpArrayShapingSubscript, OmpClausePayload, OmpCount, OmpDependence,
    OmpDistDataPolicy, OmpDistDataPolicyKind, OmpDoacrossIteration, OmpDoacrossOffset,
    OmpDoacrossVectorItem, OmpForeignRuntimeIdentifier, OmpImpexConstant, OmpImpexType,
    OmpInductionModifier, OmpInteropInitModifiers, OmpInteropType, OmpLocator, OmpMemorySpace,
    OmpParameterListItem, OmpParameterRange, OmpPreferenceSelector, OmpPreferenceSpecification,
    OrderKind, OrderModifier, OriginalSharing, PredefinedAllocator, ProcBind, ReductionModifier,
    RequireModifier, ScanClauseMode, ScheduleKind, ScheduleModifier, SeverityKind, ThreadsetKind,
    UsesAllocatorKind, UsesAllocatorSourceSyntax, UsesAllocatorSpec,
};
pub use error::{ClauseError, IntegerRange};
pub use expression::{
    BinaryOperator, Expression, ExpressionAst, ExpressionError, ExpressionKind,
    MAX_STRUCTURAL_NESTING_DEPTH, UnaryOperator,
};
pub use variable::{Identifier, IdentifierError, LValue, LValueError, Variable, VariableError};

mod clause;
mod error;
mod expression;
mod variable;
