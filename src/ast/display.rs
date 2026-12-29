//! Text of complete directives and clauses.
//!
//! The output leaves out the sentinel (`#pragma omp`, `!$acc`, …), so that the
//! same text also names a directive inside a `metadirective` or `apply`
//! clause. It is written from the typed tree alone. Standardized historical
//! spellings that the tree records are kept.

use std::fmt::{self, Display, Formatter};

use super::*;
use crate::ir::{
    AdjustArgsModifier, AllocateSourceSyntax, DefaultKind, DependIterator, LinearSourceSyntax,
    MapModifier, MapTypeSpelling, OmpAppendOperation, OmpApplyLoopKind, OmpApplyLoopModifier,
    OmpCount, OmpDependence, OmpDoacrossIteration, OmpDoacrossOffset, OmpDoacrossVectorItem,
    OmpForeignRuntimeIdentifier, OmpInductionModifier, OmpInteropInitModifiers,
    OmpParameterListItem, OmpParameterRange, OmpPreferenceSelector, OmpPreferenceSpecification,
    ReductionModifier, RequireModifier, UsesAllocatorSourceSyntax, UsesAllocatorSpec,
};

/// Writes the elements with `separator` between them.
struct Joined<'a, T>(&'a [T], &'static str);

impl<T: Display> Display for Joined<'_, T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        for (index, element) in self.0.iter().enumerate() {
            if index != 0 {
                f.write_str(self.1)?;
            }
            element.fmt(f)?;
        }
        Ok(())
    }
}

const fn list<T>(elements: &[T]) -> Joined<'_, T> {
    Joined(elements, ", ")
}

/// Arguments of a clause: modifiers, each with its own separator, and the rest.
///
/// The parentheses only appear when there is something to put into them.
struct Arguments<'a, 'f> {
    formatter: &'a mut Formatter<'f>,
    open: bool,
    modifiers: usize,
    behind: usize,
}

impl<'a, 'f> Arguments<'a, 'f> {
    fn new(formatter: &'a mut Formatter<'f>) -> Self {
        Self {
            formatter,
            open: false,
            modifiers: 0,
            behind: 0,
        }
    }

    fn open(&mut self) -> fmt::Result {
        if !self.open {
            self.open = true;
            self.formatter.write_str("(")?;
        }
        Ok(())
    }

    /// One modifier of the comma-separated list before the colon.
    fn modifier(&mut self, modifier: impl Display) -> fmt::Result {
        self.open()?;
        if self.modifiers != 0 {
            self.formatter.write_str(", ")?;
        }
        self.modifiers += 1;
        write!(self.formatter, "{modifier}")
    }

    fn modifier_if(&mut self, present: bool, modifier: impl Display) -> fmt::Result {
        if present {
            self.modifier(modifier)?;
        }
        Ok(())
    }

    /// Ends a list of modifiers that isn't empty with a colon.
    fn end_modifiers(&mut self) -> fmt::Result {
        if self.modifiers != 0 {
            self.modifiers = 0;
            self.formatter.write_str(": ")?;
        }
        Ok(())
    }

    fn value(&mut self, value: impl Display) -> fmt::Result {
        self.end_modifiers()?;
        self.open()?;
        write!(self.formatter, "{value}")
    }

    /// One modifier of the comma-separated list behind the arguments.
    fn modifier_behind(&mut self, modifier: impl Display) -> fmt::Result {
        let separator = if self.behind == 0 { ": " } else { ", " };
        self.behind += 1;
        write!(self.formatter, "{separator}{modifier}")
    }

    fn value_if(&mut self, value: Option<impl Display>) -> fmt::Result {
        match value {
            Some(value) => self.value(value),
            None => Ok(()),
        }
    }

    fn finish(self) -> fmt::Result {
        if self.modifiers != 0 {
            // nowait(target:)
            self.formatter.write_str(":")?;
        }
        if self.open {
            self.formatter.write_str(")")?;
        }
        Ok(())
    }
}

/// `name(argument)`.
struct Call<N, A>(N, A);

impl<N: Display, A: Display> Display for Call<N, A> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}({})", self.0, self.1)
    }
}

/// `iterator(...)`.
fn iterators(iterators: &[DependIterator]) -> Call<&'static str, Joined<'_, DependIterator>> {
    Call("iterator", list(iterators))
}

// -------------------------------------------------------------------------
// OpenMP
// -------------------------------------------------------------------------

impl Display for OmpDirective {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.write_name(f)?;
        if let Some(parameter) = self.parameter() {
            parameter.fmt(f)?;
        }
        for clause in self.clauses() {
            f.write_str(match clause.source_separator() {
                OmpClauseSourceSeparator::Space => " ",
                OmpClauseSourceSeparator::Comma => ", ",
            })?;
            clause.fmt(f)?;
        }
        Ok(())
    }
}

impl OmpDirective {
    /// Writes the directive's name with the spelling that OpenMP 6.0 added, if
    /// the source has it. Blanks that Fortran allows to omit are written.
    fn write_name(&self, f: &mut Formatter<'_>) -> fmt::Result {
        use OmpDirectiveKind as Kind;
        f.write_str(match (self.source_alias(), self.kind()) {
            // The sentinel is the name.
            (_, Kind::Ompx) => "",
            (Some(OmpDirectiveSourceAlias::FortranRedundantOmp), Kind::Teams) => "omp teams",
            (Some(OmpDirectiveSourceAlias::OpenMp60Underscore), kind) => match kind {
                Kind::BeginDeclareTarget => "begin declare_target",
                Kind::BeginDeclareVariant => "begin declare_variant",
                Kind::CancellationPoint => "cancellation_point",
                Kind::DeclareInduction => "declare_induction",
                Kind::DeclareMapper => "declare_mapper",
                Kind::DeclareReduction => "declare_reduction",
                Kind::DeclareSimd => "declare_simd",
                Kind::DeclareTarget => "declare_target",
                Kind::DeclareVariant => "declare_variant",
                Kind::EndDeclareTarget => "end declare_target",
                Kind::EndDeclareVariant => "end declare_variant",
                Kind::EndTargetData => "end target_data",
                Kind::TargetData => "target_data",
                Kind::TargetEnterData => "target_enter_data",
                Kind::TargetExitData => "target_exit_data",
                Kind::TargetUpdate => "target_update",
                Kind::TaskIteration => "task_iteration",
                kind => kind.as_str(),
            },
            (_, kind) => kind.as_str(),
        })
    }
}

/// The parameter with everything that separates it from the directive's name.
impl Display for OmpDirectiveParameter {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::AllocateList(items) | Self::ThreadprivateList(items) => {
                write!(f, "({})", list(items))
            }
            Self::GroupprivateList(items) => write!(f, "({})", list(items)),
            Self::DeclareTargetList(items) => write!(f, "({})", list(items)),
            Self::DeclareMapper(mapper) => mapper.fmt(f),
            Self::DeclareVariant(target) => match target.base() {
                Some(base) => write!(f, "({base}: {})", target.variant()),
                None => write!(f, "({})", target.variant()),
            },
            Self::Depobj(object) => write!(f, "({object})"),
            Self::Construct(construct) => write!(f, " {construct}"),
            Self::CriticalSection(name) => write!(f, "({name})"),
            Self::FlushList(items) => write!(f, "({})", list(items)),
            Self::DeclareReduction(reduction) => reduction.fmt(f),
            Self::DeclareInduction(induction) => write!(
                f,
                "({}: {})",
                induction.identifier(),
                list(induction.type_specifiers())
            ),
            Self::DeclareSimd(target) => {
                let hash = if target.hash_prefixed() { "#" } else { "" };
                write!(f, "({hash}{})", target.function())
            }
            Self::Ompx(payload) => Joined(payload.items(), " ").fmt(f),
        }
    }
}

impl Display for OmpConstructType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Parallel => "parallel",
            Self::Sections => "sections",
            Self::For => "for",
            Self::Taskgroup => "taskgroup",
        })
    }
}

impl Display for OmpMapperId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str("default"),
            Self::User(name) => name.fmt(f),
        }
    }
}

impl Display for OmpDeclareMapper {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("(")?;
        if let Some(identifier) = self.identifier() {
            write!(f, "{identifier}: ")?;
        }
        let separator = match self.declarator_separator {
            OmpDeclaratorSeparator::Adjacent => "",
            OmpDeclaratorSeparator::Space => " ",
            OmpDeclaratorSeparator::DoubleColon => " :: ",
        };
        write!(f, "{}{separator}{})", self.type_name(), self.variable())
    }
}

impl Display for OmpDeclareReduction {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "({}: {}", self.identifier(), list(self.type_names()))?;
        match self.source_syntax() {
            OmpDeclareReductionSyntax::InlineCombiner => write!(f, ": {})", self.combiner())?,
            OmpDeclareReductionSyntax::CombinerClause => {
                write!(f, ") combiner({})", self.combiner())?;
            }
        }
        match self.initializer() {
            Some(initializer) => write!(f, " initializer({initializer})"),
            None => Ok(()),
        }
    }
}

impl Display for OmpInductionTypeSpecifier {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Same(type_name) => type_name.fmt(f),
            Self::Pair { variable, step } => write!(f, "({variable}, {step})"),
        }
    }
}

impl OmpClause {
    /// The clause's name as written, which differs for historical spellings.
    fn written_name(&self) -> &'static str {
        use OmpClauseSourceAlias as Alias;
        match self.source_alias() {
            Some(
                Alias::DependSource
                | Alias::DependSourceCurrent
                | Alias::DependSink
                | Alias::DependSinkPreviousCurrent,
            ) => OmpClauseKind::Depend.as_str(),
            Some(Alias::MetadirectiveDefault) => OmpClauseKind::Default.as_str(),
            Some(Alias::DeclareTargetTo) => OmpClauseKind::To.as_str(),
            Some(
                Alias::ProcBindMaster
                | Alias::DoacrossSourceEmpty
                | Alias::ReductionOriginalPositional,
            )
            | None => match self.kind() {
                OmpClauseKind::DepobjUpdate => OmpClauseKind::Update.as_str(),
                kind => kind.as_str(),
            },
        }
    }
}

impl Display for OmpClause {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if let OmpClausePayload::Requirement {
            requirement: RequireModifier::ExtImplementationDefinedRequirement(Some(name)),
            ..
        } = self.payload()
        {
            write!(f, "ext_{name}")?;
        } else {
            f.write_str(self.written_name())?;
        }
        let mut arguments = Arguments::new(f);
        let construct = self.directive_name_modifier().map(OmpDirectiveKind::as_str);
        match construct {
            Some(construct) if self.kind().has_modifiers_behind_arguments() => {
                self.write_arguments(&mut arguments)?;
                arguments.modifier_behind(construct)?;
            }
            Some(construct) => {
                arguments.modifier(construct)?;
                self.write_arguments(&mut arguments)?;
            }
            None => self.write_arguments(&mut arguments)?,
        }
        arguments.finish()
    }
}

impl OmpClause {
    fn write_arguments(&self, out: &mut Arguments<'_, '_>) -> fmt::Result {
        use OmpClausePayload as P;
        match self.payload() {
            P::Bare { .. } => Ok(()),
            P::Nowait {
                do_not_synchronize: value,
            }
            | P::Nogroup {
                do_not_synchronize: value,
            }
            | P::InitComplete {
                create_init_phase: value,
            }
            | P::Branch {
                condition: value, ..
            }
            | P::Full {
                fully_unroll: value,
            }
            | P::Partial {
                unroll_factor: value,
            }
            | P::Mergeable { can_merge: value }
            | P::Untied {
                can_change_threads: value,
            }
            | P::Simd {
                apply_to_simd: value,
            }
            | P::Threads {
                apply_to_threads: value,
            }
            | P::Assumption {
                can_assume: value, ..
            }
            | P::Indirect {
                invoked_by_fptr: value,
            }
            | P::Replayable {
                replayable_expression: value,
            }
            | P::Safesync { width: value }
            | P::Transparent { impex_type: value }
            | P::GraphReset { condition: value }
            | P::Ordered { n: value }
            | P::MemoryOrder {
                use_semantics: value,
                ..
            }
            | P::AtomicOperation {
                use_semantics: value,
                ..
            }
            | P::ExtendedAtomic {
                use_semantics: value,
                ..
            } => out.value_if(value.as_ref()),
            P::Align { alignment: value }
            | P::Final { condition: value }
            | P::GraphId { value }
            | P::Hint { value }
            | P::Holds { condition: value }
            | P::Message { value }
            | P::Nocontext { condition: value }
            | P::Novariants { condition: value }
            | P::Collector { expression: value }
            | P::Priority { priority: value }
            | P::Collapse { n: value }
            | P::Safelen { length: value }
            | P::Simdlen { length: value }
            | P::If { condition: value }
            | P::ThreadLimit { limit: value }
            | P::Allocator { allocator: value }
            | P::Filter { thread_num: value } => out.value(value),
            P::Inductor { expression } => out.value(expression),
            P::ItemList { items, .. }
            | P::Uniform { parameters: items }
            | P::Scan { items, .. }
            | P::Private { items }
            | P::Shared { items }
            | P::UseDevicePtr { items }
            | P::UseDeviceAddr { items }
            | P::IsDevicePtr { items }
            | P::HasDeviceAddr { items }
            | P::Copyin { items }
            | P::Copyprivate { items } => out.value(list(items)),
            P::Sizes { sizes: values }
            | P::Permutation { positions: values }
            | P::NumThreads {
                strict: false,
                nthreads: values,
            } => out.value(list(values)),
            P::NumThreads {
                strict: true,
                nthreads,
            } => {
                out.modifier("strict")?;
                out.value(list(nthreads))
            }
            P::Counts { counts } => out.value(list(counts)),
            P::Destroy { variable } => out.value_if(variable.as_ref()),
            P::Use {
                interop_var: variable,
            }
            | P::Detach { event: variable } => out.value(variable),
            P::Enter { automap, items } => {
                out.modifier_if(*automap, "automap")?;
                out.value(list(items))
            }
            P::To {
                present,
                mapper,
                iterators: iterator_list,
                locators,
            }
            | P::From {
                present,
                mapper,
                iterators: iterator_list,
                locators,
            } => {
                out.modifier_if(*present, "present")?;
                if let Some(mapper) = mapper {
                    out.modifier(Call("mapper", mapper))?;
                }
                out.modifier_if(!iterator_list.is_empty(), iterators(iterator_list))?;
                out.value(list(locators))
            }
            P::Absent { directives } | P::Contains { directives } => {
                let names: Vec<_> = directives.iter().map(|kind| kind.as_str()).collect();
                out.value(list(&names))
            }
            P::AdjustArgs {
                operation,
                parameters,
            } => {
                out.modifier(operation)?;
                out.value(list(parameters))
            }
            P::AppendArgs { operations } => out.value(list(operations)),
            P::Apply {
                loop_modifier,
                applied_directives,
            } => {
                if let Some(modifier) = loop_modifier {
                    out.modifier(modifier)?;
                }
                out.value(list(applied_directives))
            }
            P::Induction {
                modifier,
                step,
                identifier,
                items,
            } => {
                if let Some(modifier) = modifier {
                    out.modifier(modifier)?;
                }
                out.modifier(Call("step", step))?;
                out.modifier(identifier)?;
                out.value(list(items))
            }
            P::Firstprivate { modifier, items } => {
                out.modifier_if(modifier.is_some(), "saved")?;
                out.value(list(items))
            }
            P::Lastprivate { modifier, items } => {
                if let Some(modifier) = modifier {
                    out.modifier(modifier)?;
                }
                out.value(list(items))
            }
            P::Default { category, kind } => {
                out.value(match kind {
                    DefaultKind::Shared => "shared",
                    DefaultKind::None => "none",
                    DefaultKind::Private => "private",
                    DefaultKind::Firstprivate => "firstprivate",
                })?;
                match category {
                    Some(category) => out.modifier_behind(category),
                    None => Ok(()),
                }
            }
            P::Defaultmap { behavior, category } => {
                out.value(behavior)?;
                match category {
                    Some(category) => out.modifier_behind(category),
                    None => Ok(()),
                }
            }
            P::Reduction {
                modifiers,
                operator,
                items,
                ..
            } => {
                let positional =
                    self.source_alias() == Some(OmpClauseSourceAlias::ReductionOriginalPositional);
                for modifier in modifiers {
                    match modifier {
                        ReductionModifier::Original(sharing) if positional => {
                            out.modifier(Call("original", sharing))?;
                        }
                        modifier => out.modifier(modifier)?,
                    }
                }
                out.modifier(operator)?;
                out.value(list(items))
            }
            P::Map {
                map_type,
                map_type_spelling,
                modifiers,
                mapper,
                iterators: iterator_list,
                locators,
            } => {
                for modifier in modifiers {
                    match modifier {
                        MapModifier::Iterator => out.modifier(iterators(iterator_list))?,
                        modifier => out.modifier(modifier)?,
                    }
                }
                if let Some(mapper) = mapper {
                    out.modifier(Call("mapper", mapper))?;
                }
                match (map_type_spelling, map_type) {
                    (MapTypeSpelling::Alloc, _) => out.modifier("alloc")?,
                    (MapTypeSpelling::Release, _) => out.modifier("release")?,
                    (MapTypeSpelling::Canonical, Some(map_type)) => out.modifier(map_type)?,
                    // The delete modifier is written already.
                    (MapTypeSpelling::Delete, _) | (MapTypeSpelling::Canonical, None) => {}
                }
                out.value(list(locators))
            }
            P::Depend {
                dependence,
                iterators: iterator_list,
            } => {
                out.modifier_if(!iterator_list.is_empty(), iterators(iterator_list))?;
                match dependence {
                    OmpDependence::Locators { kind, locators } => {
                        out.modifier(kind)?;
                        out.value(list(locators))
                    }
                    OmpDependence::Depobjs { objects } => {
                        out.modifier("depobj")?;
                        out.value(list(objects))
                    }
                }
            }
            P::Doacross { kind, iteration } => match self.source_alias() {
                Some(OmpClauseSourceAlias::DependSource) => out.value(kind),
                Some(OmpClauseSourceAlias::DoacrossSourceEmpty) => {
                    out.value(format_args!("{kind}:"))
                }
                _ => {
                    out.modifier(kind)?;
                    out.value(iteration)
                }
            },
            P::Affinity {
                iterators: iterator_list,
                locators,
            } => {
                out.modifier_if(!iterator_list.is_empty(), iterators(iterator_list))?;
                out.value(list(locators))
            }
            P::Schedule {
                kind,
                modifiers,
                chunk_size,
            } => {
                for modifier in modifiers {
                    out.modifier(modifier)?;
                }
                out.value(kind)?;
                match chunk_size {
                    Some(size) => out.value(format_args!(", {size}")),
                    None => Ok(()),
                }
            }
            P::DistSchedule { kind, chunk_size } => {
                out.value(kind)?;
                match chunk_size {
                    Some(size) => out.value(format_args!(", {size}")),
                    None => Ok(()),
                }
            }
            P::Linear {
                modifier,
                items,
                step,
                source_syntax,
            } => match (source_syntax, modifier) {
                (LinearSourceSyntax::CanonicalModifiers, _) => {
                    out.value(list(items))?;
                    if let Some(modifier) = modifier {
                        out.modifier_behind(modifier)?;
                    }
                    match step {
                        Some(step) => out.modifier_behind(Call("step", step)),
                        None => Ok(()),
                    }
                }
                (_, modifier) => {
                    match modifier {
                        Some(modifier) => out.value(Call(modifier, list(items)))?,
                        None => out.value(list(items))?,
                    }
                    match step {
                        Some(step) => out.modifier_behind(step),
                        None => Ok(()),
                    }
                }
            },
            P::Aligned { items, alignment } => {
                out.value(list(items))?;
                match alignment {
                    Some(alignment) => out.modifier_behind(alignment),
                    None => Ok(()),
                }
            }
            P::Threadset(kind) => out.value(kind),
            P::Memscope(kind) => out.value(kind),
            P::Looprange { first, count } => out.value(format_args!("{first}, {count}")),
            P::ProcBind(crate::ir::ProcBind::Primary)
                if self.source_alias() == Some(OmpClauseSourceAlias::ProcBindMaster) =>
            {
                out.value("master")
            }
            P::ProcBind(kind) => out.value(kind),
            P::Bind(kind) => out.value(kind),
            P::Device {
                modifier,
                device_num,
            } => {
                if let Some(modifier) = modifier {
                    out.modifier(modifier)?;
                }
                out.value(device_num)
            }
            P::DeviceType(kind) => out.value(kind),
            P::At(kind) => out.value(kind),
            P::Severity(kind) => out.value(kind),
            P::InitInterop {
                interop_types,
                preferences,
                variable,
            } => {
                write_interop_modifiers(out, interop_types, preferences)?;
                out.value(variable)
            }
            P::InitDepobj {
                dependence,
                locator,
                variable,
            } => {
                out.modifier(Call(dependence, locator))?;
                out.value(variable)
            }
            P::Fail { order } => out.value(order),
            P::Order { modifier, kind } => {
                if let Some(modifier) = modifier {
                    out.modifier(modifier)?;
                }
                out.value(kind)
            }
            P::NumTeams {
                lower_bound,
                upper_bound,
            } => {
                if let Some(lower_bound) = lower_bound {
                    out.modifier(lower_bound)?;
                }
                out.value(upper_bound)
            }
            P::Allocate {
                allocator,
                alignment,
                items,
                source_syntax,
            } => {
                match source_syntax {
                    AllocateSourceSyntax::Unmodified => {}
                    AllocateSourceSyntax::SimpleAllocator => {
                        if let Some(allocator) = allocator {
                            out.modifier(allocator)?;
                        }
                    }
                    AllocateSourceSyntax::Modifiers => {
                        if let Some(allocator) = allocator {
                            out.modifier(Call("allocator", allocator))?;
                        }
                        if let Some(alignment) = alignment {
                            out.modifier(Call("align", alignment))?;
                        }
                    }
                }
                out.value(list(items))
            }
            P::Grainsize { modifier, grain } => {
                if let Some(modifier) = modifier {
                    out.modifier(modifier)?;
                }
                out.value(grain)
            }
            P::NumTasks { modifier, num } => {
                if let Some(modifier) = modifier {
                    out.modifier(modifier)?;
                }
                out.value(num)
            }
            P::UsesAllocators { allocators } => {
                let with_modifiers = |entry: &UsesAllocatorSpec| {
                    entry.source_syntax() == UsesAllocatorSourceSyntax::Modifier
                };
                if !allocators.iter().any(with_modifiers) {
                    return out.value(list(allocators));
                }
                // Each specification has its own modifiers.
                for (index, entry) in allocators.iter().enumerate() {
                    if index != 0 {
                        out.value("; ")?;
                    }
                    if let Some(memspace) = entry.memspace() {
                        out.modifier(Call("memspace", memspace))?;
                    }
                    if let Some(traits) = entry.traits() {
                        out.modifier(Call("traits", traits))?;
                    }
                    out.value(entry.allocator())?;
                }
                Ok(())
            }
            P::Requirement {
                requirement: RequireModifier::AtomicDefaultMemOrder(order),
                ..
            } => out.value(order),
            P::Requirement { required, .. } => out.value_if(required.as_ref()),
            P::DepobjUpdate {
                dependence,
                variable,
            } => match variable {
                Some(variable) => {
                    out.modifier(dependence)?;
                    out.value(variable)
                }
                None => out.value(dependence),
            },
            P::MetadirectiveSelector { kind, selector } => {
                out.value(selector)?;
                if *kind == OmpClauseKind::When && selector.nested_directive().is_none() {
                    out.value(":")?;
                }
                Ok(())
            }
        }
    }
}

fn write_interop_modifiers(
    out: &mut Arguments<'_, '_>,
    interop_types: &[crate::ir::OmpInteropType],
    preferences: &[OmpPreferenceSpecification],
) -> fmt::Result {
    out.modifier_if(
        !preferences.is_empty(),
        Call("prefer_type", list(preferences)),
    )?;
    for interop_type in interop_types {
        out.modifier(interop_type)?;
    }
    Ok(())
}

impl Display for OmpCount {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fill => f.write_str("omp_fill"),
            Self::Expression(value) => value.fmt(f),
        }
    }
}

impl Display for AdjustArgsModifier {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Nothing => "nothing",
            Self::NeedDevicePtr => "need_device_ptr",
            Self::NeedDeviceAddr => "need_device_addr",
        })
    }
}

impl Display for OmpParameterListItem {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => name.fmt(f),
            Self::Position(position) => position.fmt(f),
            Self::Range(range) => range.fmt(f),
        }
    }
}

impl Display for OmpParameterRange {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if let Some(lower) = self.lower() {
            lower.fmt(f)?;
        }
        f.write_str(":")?;
        match self.upper() {
            Some(upper) => upper.fmt(f),
            None => Ok(()),
        }
    }
}

impl Display for OmpAppendOperation {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let Self::Interop(modifiers) = self;
        write!(f, "interop({modifiers})")
    }
}

impl Display for OmpInteropInitModifiers {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if !self.preferences.is_empty() {
            Call("prefer_type", list(&self.preferences)).fmt(f)?;
            if !self.interop_types.is_empty() {
                f.write_str(", ")?;
            }
        }
        list(&self.interop_types).fmt(f)
    }
}

impl Display for OmpPreferenceSpecification {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ForeignRuntime(identifier) => identifier.fmt(f),
            Self::Selectors(selectors) => write!(f, "{{{}}}", list(selectors)),
        }
    }
}

impl Display for OmpPreferenceSelector {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::ForeignRuntime(identifier) => write!(f, "fr({identifier})"),
            Self::Attributes(literals) => {
                f.write_str("attr(")?;
                for (index, literal) in literals.iter().enumerate() {
                    if index != 0 {
                        f.write_str(", ")?;
                    }
                    literal.fmt(f)?;
                }
                f.write_str(")")
            }
        }
    }
}

impl Display for OmpForeignRuntimeIdentifier {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::StringLiteral(literal) => literal.fmt(f),
            Self::ConstantExpression(value) => value.fmt(f),
        }
    }
}

impl Display for OmpApplyLoopModifier {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self.kind {
            OmpApplyLoopKind::Fused => "fused",
            OmpApplyLoopKind::Grid => "grid",
            OmpApplyLoopKind::Identity => "identity",
            OmpApplyLoopKind::Interchanged => "interchanged",
            OmpApplyLoopKind::Intratile => "intratile",
            OmpApplyLoopKind::Offsets => "offsets",
            OmpApplyLoopKind::Reversed => "reversed",
            OmpApplyLoopKind::Split => "split",
            OmpApplyLoopKind::Unrolled => "unrolled",
        })?;
        if self.indices.is_empty() {
            return Ok(());
        }
        write!(f, "({})", list(&self.indices))
    }
}

impl Display for OmpInductionModifier {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Relaxed => "relaxed",
            Self::Strict => "strict",
        })
    }
}

impl Display for OmpDoacrossIteration {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Current => f.write_str("omp_cur_iteration"),
            Self::PreviousCurrent => f.write_str("omp_cur_iteration - 1"),
            Self::Vector(items) => list(items).fmt(f),
        }
    }
}

impl Display for OmpDoacrossVectorItem {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.variable.fmt(f)?;
        match &self.offset {
            Some(OmpDoacrossOffset::Add(value)) => write!(f, " + {value}"),
            Some(OmpDoacrossOffset::Subtract(value)) => write!(f, " - {value}"),
            None => Ok(()),
        }
    }
}

/// An allocator without modifiers, followed by its traits in the historical
/// syntax.
impl Display for UsesAllocatorSpec {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.allocator().fmt(f)?;
        match self.traits() {
            Some(traits) => write!(f, "({traits})"),
            None => Ok(()),
        }
    }
}

impl Display for OmpSelector {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        list(self.entries()).fmt(f)?;
        match self.nested_directive() {
            Some(directive) if self.entries().is_empty() => directive.fmt(f),
            Some(directive) => write!(f, ": {directive}"),
            None => Ok(()),
        }
    }
}

impl Display for OmpSelectorEntry {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Device { traits } => write!(f, "device={{{}}}", list(traits)),
            Self::TargetDevice { traits } => write!(f, "target_device={{{}}}", list(traits)),
            Self::Implementation { traits } => {
                write!(f, "implementation={{{}}}", list(traits))
            }
            Self::User { score, condition } => {
                f.write_str("user={condition(")?;
                write_score(f, score.as_deref())?;
                write!(f, "{condition})}}")
            }
            Self::Construct { constructs } => write!(f, "construct={{{}}}", list(constructs)),
        }
    }
}

fn write_score(f: &mut Formatter<'_>, score: Option<&Expression>) -> fmt::Result {
    match score {
        Some(score) => write!(f, "score({score}): "),
        None => Ok(()),
    }
}

impl Display for OmpSelectorNameListKind {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Kind => "kind",
            Self::Isa => "isa",
            Self::Arch => "arch",
            Self::Vendor => "vendor",
            Self::Extension => "extension",
        })
    }
}

impl Display for OmpSelectorNameListTrait {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}(", self.kind())?;
        write_score(f, self.score())?;
        write!(f, "{})", list(self.properties()))
    }
}

impl Display for OmpSelectorDeviceTrait {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::NameList(names) => names.fmt(f),
            Self::DeviceNum(number) => write!(f, "device_num({number})"),
            Self::Uid(value) => write!(f, "uid({value})"),
            Self::Extension(extension) => extension.fmt(f),
        }
    }
}

impl Display for OmpSelectorImplementationTrait {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        use OmpSelectorImplementationTraitKind as Kind;
        let score = self.score();
        match self.kind() {
            Kind::NameList(names) => {
                write!(f, "{}(", names.kind())?;
                write_score(f, score.or(names.score()))?;
                write!(f, "{})", list(names.properties()))
            }
            Kind::AtomicDefaultMemOrder(order) => {
                f.write_str("atomic_default_mem_order(")?;
                write_score(f, score)?;
                write!(f, "{order})")
            }
            Kind::Requirement(requirement) => {
                requirement.fmt(f)?;
                match score {
                    Some(score) => write!(f, "(score({score}))"),
                    None => Ok(()),
                }
            }
            Kind::Requires(requirements) => {
                f.write_str("requires(")?;
                write_score(f, score)?;
                write!(f, "{})", list(requirements))
            }
            Kind::Extension(extension) => {
                extension.name().fmt(f)?;
                if score.is_none() && extension.properties().is_empty() {
                    return Ok(());
                }
                f.write_str("(")?;
                write_score(f, score)?;
                write!(f, "{})", list(extension.properties()))
            }
        }
    }
}

impl Display for OmpSelectorRequirement {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.requirement().fmt(f)?;
        match self.required() {
            Some(required) => write!(f, "({required})"),
            None => Ok(()),
        }
    }
}

impl Display for OmpSelectorExtensionTrait {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.name().fmt(f)?;
        if self.properties().is_empty() {
            return Ok(());
        }
        write!(f, "({})", list(self.properties()))
    }
}

impl Display for OmpSelectorExtensionProperty {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(name) => name.fmt(f),
            Self::Call { name, properties } => write!(f, "{name}({})", list(properties)),
            Self::ConstantInteger(value) => value.fmt(f),
        }
    }
}

impl Display for OmpSelectorConstruct {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let directive = self.directive();
        if self.score().is_none() && directive.clauses().is_empty() {
            return directive.fmt(f);
        }
        write!(f, "{}(", directive.kind().as_str())?;
        write_score(f, self.score())?;
        write!(f, "{})", list(directive.clauses()))
    }
}

// -------------------------------------------------------------------------
// OpenACC
// -------------------------------------------------------------------------

impl Display for AccDirective {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.kind().as_str())?;
        if let Some(parameter) = self.parameter() {
            parameter.fmt(f)?;
        }
        for clause in self.clauses() {
            write!(f, " {clause}")?;
        }
        Ok(())
    }
}

/// The parameter with everything that separates it from the directive's name.
impl Display for AccDirectiveParameter {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cache(cache) => {
                let readonly = if cache.readonly() { "readonly: " } else { "" };
                write!(f, "({readonly}{})", list(cache.items()))
            }
            Self::Wait(wait) => {
                let mut out = Arguments::new(f);
                write_wait(
                    &mut out,
                    wait.devnum(),
                    wait.has_queues_keyword(),
                    wait.queues(),
                )?;
                out.finish()
            }
            Self::Routine(routine) => write!(f, "({})", routine.name()),
            Self::End(kind) => write!(f, " {}", kind.as_str()),
        }
    }
}

fn write_wait(
    out: &mut Arguments<'_, '_>,
    devnum: Option<&Expression>,
    queues_keyword: bool,
    queues: &[Expression],
) -> fmt::Result {
    if let Some(devnum) = devnum {
        out.value(format_args!("devnum: {devnum}: "))?;
    }
    if queues_keyword {
        out.value("queues: ")?;
    }
    if queues.is_empty() {
        return Ok(());
    }
    out.value(list(queues))
}

impl Display for AccClauseSourceAlias {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::PCopy => "pcopy",
            Self::PresentOrCopy => "present_or_copy",
            Self::PCopyIn => "pcopyin",
            Self::PresentOrCopyIn => "present_or_copyin",
            Self::PCopyOut => "pcopyout",
            Self::PresentOrCopyOut => "present_or_copyout",
            Self::PCreate => "pcreate",
            Self::PresentOrCreate => "present_or_create",
            Self::UpdateHost => "host",
        })
    }
}

impl Display for AccClause {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self.source_alias() {
            Some(alias) => alias.fmt(f)?,
            None => f.write_str(self.kind().as_str())?,
        }
        let mut arguments = Arguments::new(f);
        self.payload().write_arguments(&mut arguments)?;
        arguments.finish()
    }
}

impl AccClausePayload {
    fn write_arguments(&self, out: &mut Arguments<'_, '_>) -> fmt::Result {
        match self {
            Self::Bare { .. } => Ok(()),
            Self::Expression { value, .. } => out.value(value),
            Self::NumGangs(values) => out.value(list(values)),
            Self::Tile(sizes) => out.value(list(sizes)),
            Self::ItemList { items, .. } => out.value(list(items)),
            Self::Bind(target) => out.value(target),
            Self::Indirect(target) => out.value_if(target.as_ref()),
            Self::Collapse(collapse) => {
                out.modifier_if(collapse.force(), "force")?;
                out.value(collapse.count())
            }
            Self::Default(kind) => out.value(match kind {
                AccDefaultKind::None => "none",
                AccDefaultKind::Present => "present",
            }),
            Self::Copy(copy) => write_data(out, copy.modifiers(), copy.variables()),
            Self::Create(create) => write_data(out, create.modifiers(), create.variables()),
            Self::Data(data) => out.value(list(data.variables())),
            Self::DeviceType(types) => out.value(list(types)),
            Self::Gang(gang) => match gang.arguments() {
                [] => Ok(()),
                arguments => out.value(list(arguments)),
            },
            Self::Worker(worker) => {
                out.modifier_if(worker.modifier() == Some(AccWorkerModifier::Num), "num")?;
                out.value_if(worker.expression())
            }
            Self::Vector(vector) => {
                out.modifier_if(
                    vector.modifier() == Some(AccVectorModifier::Length),
                    "length",
                )?;
                out.value_if(vector.expression())
            }
            Self::Wait(wait) => {
                write_wait(out, wait.devnum(), wait.has_queues_keyword(), wait.queues())
            }
            Self::Reduction(reduction) => {
                out.modifier(reduction.operator())?;
                out.value(list(reduction.variables()))
            }
        }
    }
}

fn write_data(
    out: &mut Arguments<'_, '_>,
    modifiers: &[AccDataModifier],
    variables: &[ClauseItem],
) -> fmt::Result {
    for modifier in modifiers {
        out.modifier(modifier)?;
    }
    out.value(list(variables))
}

impl Display for AccDataModifier {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Always => "always",
            Self::AlwaysIn => "alwaysin",
            Self::AlwaysOut => "alwaysout",
            Self::Capture => "capture",
            Self::Readonly => "readonly",
            Self::Zero => "zero",
        })
    }
}

impl Display for AccBindTarget {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(name) => name.fmt(f),
            Self::StringLiteral(literal) => literal.fmt(f),
        }
    }
}

impl Display for AccSizeExpression {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Automatic => f.write_str("*"),
            Self::Expression(value) => value.fmt(f),
        }
    }
}

impl Display for AccDeviceType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Host => f.write_str("host"),
            Self::Wildcard => f.write_str("*"),
            Self::Multicore => f.write_str("multicore"),
            Self::Default => f.write_str("default"),
            Self::Named(name) => name.fmt(f),
        }
    }
}

impl Display for AccGangArgument {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Positional(value) => value.fmt(f),
            Self::Num(value) => write!(f, "num: {value}"),
            Self::Dim(value) => write!(f, "dim: {value}"),
            Self::Static(value) => write!(f, "static: {value}"),
        }
    }
}

impl Display for AccReductionOperator {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Max => "max",
            Self::Min => "min",
            Self::BitAnd => "&",
            Self::BitOr => "|",
            Self::BitXor => "^",
            Self::LogAnd => "&&",
            Self::LogOr => "||",
            Self::FortAnd => ".and.",
            Self::FortOr => ".or.",
            Self::FortEqv => ".eqv.",
            Self::FortNeqv => ".neqv.",
            Self::FortIand => "iand",
            Self::FortIor => "ior",
            Self::FortIeor => "ieor",
        })
    }
}
