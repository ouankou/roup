//! Every word that has a meaning in a directive or in a host language.
//!
//! `Keyword::from_text` is the only place that compares the text of words.
//! The lexer calls it once for each word; the parsers compare keywords.

use crate::version::{CStandard, CppStandard, HostLanguageProfile};

macro_rules! keywords {
    ($( $variant:ident = $text:literal ),+ $(,)?) => {
        /// A word with a meaning. Whether it has that meaning depends on where
        /// it stands: a variable can be called `private`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(u16)]
        pub enum Keyword {
            $( $variant, )+
        }

        impl Keyword {
            pub const ALL: &'static [Self] = &[ $( Self::$variant, )+ ];

            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $( Self::$variant => $text, )+
                }
            }

            pub(crate) fn from_text(text: &str) -> Option<Self> {
                match text {
                    $( $text => Some(Self::$variant), )+
                    _ => None,
                }
            }
        }
    };
}

keywords! {
    CAlignas = "_Alignas",
    CAlignof = "_Alignof",
    CAtomic = "_Atomic",
    CBitInt = "_BitInt",
    CBool = "_Bool",
    CComplex = "_Complex",
    CDecimal128 = "_Decimal128",
    CDecimal32 = "_Decimal32",
    CDecimal64 = "_Decimal64",
    CGeneric = "_Generic",
    CImaginary = "_Imaginary",
    CNoreturn = "_Noreturn",
    CStaticAssert = "_Static_assert",
    CThreadLocal = "_Thread_local",
    GnuAlignof = "__alignof",
    GnuAlignofUnderscored = "__alignof__",
    GnuInt128 = "__int128",
    GnuRestrict = "__restrict",
    GnuRestrictUnderscored = "__restrict__",
    GnuTypeof = "__typeof",
    GnuTypeofUnderscored = "__typeof__",
    Absent = "absent",
    Acc = "acc",
    AcqRel = "acq_rel",
    Acquire = "acquire",
    AdjustArgs = "adjust_args",
    Affinity = "affinity",
    Aggregate = "aggregate",
    Align = "align",
    Alignas = "alignas",
    Aligned = "aligned",
    Alignof = "alignof",
    All = "all",
    Alloc = "alloc",
    Allocatable = "allocatable",
    Allocate = "allocate",
    Allocator = "allocator",
    Allocators = "allocators",
    Always = "always",
    Alwaysin = "alwaysin",
    Alwaysout = "alwaysout",
    Amd = "amd",
    Ancestor = "ancestor",
    And = "and",
    AndEq = "and_eq",
    Any = "any",
    AppendArgs = "append_args",
    Apply = "apply",
    ApplyToSimd = "apply_to_simd",
    ApplyToThreads = "apply_to_threads",
    Arch = "arch",
    Arm = "arm",
    Asm = "asm",
    Assume = "assume",
    Assumes = "assumes",
    Async = "async",
    At = "at",
    Atomic = "atomic",
    AtomicDefaultMemOrder = "atomic_default_mem_order",
    Attach = "attach",
    Attr = "attr",
    Auto = "auto",
    Automap = "automap",
    Barrier = "barrier",
    Begin = "begin",
    Bind = "bind",
    Bitand = "bitand",
    Bitor = "bitor",
    Block = "block",
    // High Performance Fortran writes the distributions in capitals.
    BlockUpper = "BLOCK",
    Bool = "bool",
    Break = "break",
    Bsc = "bsc",
    Cache = "cache",
    CanAssume = "can_assume",
    CanChangeThreads = "can_change_threads",
    CanMerge = "can_merge",
    Cancel = "cancel",
    Cancellation = "cancellation",
    CancellationPoint = "cancellation_point",
    Capture = "capture",
    Case = "case",
    Catch = "catch",
    Cgroup = "cgroup",
    Char = "char",
    Char16T = "char16_t",
    Char32T = "char32_t",
    Char8T = "char8_t",
    Character = "character",
    Class = "class",
    Close = "close",
    CoAwait = "co_await",
    CoReturn = "co_return",
    CoYield = "co_yield",
    Collapse = "collapse",
    Collector = "collector",
    Combiner = "combiner",
    Compare = "compare",
    Compilation = "compilation",
    Compl = "compl",
    Complex = "complex",
    Concept = "concept",
    Concurrent = "concurrent",
    Condition = "condition",
    Conditional = "conditional",
    Const = "const",
    ConstCast = "const_cast",
    Consteval = "consteval",
    Constexpr = "constexpr",
    Constinit = "constinit",
    Construct = "construct",
    Contains = "contains",
    Continue = "continue",
    Copy = "copy",
    Copyin = "copyin",
    Copyout = "copyout",
    Copyprivate = "copyprivate",
    Counts = "counts",
    Cpu = "cpu",
    Cray = "cray",
    Create = "create",
    CreateInitPhase = "create_init_phase",
    Critical = "critical",
    Cyclic = "cyclic",
    CyclicUpper = "CYCLIC",
    Data = "data",
    Declare = "declare",
    DeclareInduction = "declare_induction",
    DeclareMapper = "declare_mapper",
    DeclareReduction = "declare_reduction",
    DeclareSimd = "declare_simd",
    DeclareTarget = "declare_target",
    DeclareVariant = "declare_variant",
    Decltype = "decltype",
    Default = "default",
    DefaultAsync = "default_async",
    Defaultmap = "defaultmap",
    Delete = "delete",
    Depend = "depend",
    Depobj = "depobj",
    DepobjUpdate = "depobj_update",
    Destroy = "destroy",
    Detach = "detach",
    Device = "device",
    DeviceNum = "device_num",
    DeviceResident = "device_resident",
    DeviceSafesync = "device_safesync",
    DeviceType = "device_type",
    Deviceptr = "deviceptr",
    Devnum = "devnum",
    Dim = "dim",
    Dispatch = "dispatch",
    DistData = "dist_data",
    DistSchedule = "dist_schedule",
    Distribute = "distribute",
    Do = "do",
    DoNotSynchronize = "do_not_synchronize",
    Doacross = "doacross",
    Double = "double",
    DoubleComplex = "doublecomplex",
    DoublePrecision = "doubleprecision",
    Dtype = "dtype",
    Duplicate = "duplicate",
    DuplicateUpper = "DUPLICATE",
    Dynamic = "dynamic",
    DynamicAllocators = "dynamic_allocators",
    DynamicCast = "dynamic_cast",
    Else = "else",
    End = "end",
    Enter = "enter",
    Enum = "enum",
    Eq = "eq",
    Eqv = "eqv",
    Error = "error",
    Exclusive = "exclusive",
    Execution = "execution",
    Exit = "exit",
    Explicit = "explicit",
    Export = "export",
    Extension = "extension",
    Extern = "extern",
    Fail = "fail",
    False = "false",
    Fatal = "fatal",
    Filter = "filter",
    Final = "final",
    Finalize = "finalize",
    Firstprivate = "firstprivate",
    Float = "float",
    Flush = "flush",
    For = "for",
    Force = "force",
    Fpga = "fpga",
    Fr = "fr",
    Friend = "friend",
    From = "from",
    Fujitsu = "fujitsu",
    Full = "full",
    FullyUnroll = "fully_unroll",
    Fuse = "fuse",
    Fused = "fused",
    Gang = "gang",
    Ge = "ge",
    Gnu = "gnu",
    Goto = "goto",
    Gpu = "gpu",
    Grainsize = "grainsize",
    GraphId = "graph_id",
    GraphReset = "graph_reset",
    Grid = "grid",
    Groupprivate = "groupprivate",
    Gt = "gt",
    Guided = "guided",
    HasDeviceAddr = "has_device_addr",
    Hint = "hint",
    Holds = "holds",
    Host = "host",
    HostData = "host_data",
    Iand = "iand",
    Ibm = "ibm",
    Identity = "identity",
    Ieor = "ieor",
    If = "if",
    IfPresent = "if_present",
    ImpexType = "impex_type",
    Implementation = "implementation",
    In = "in",
    InReduction = "in_reduction",
    Inbranch = "inbranch",
    Inclusive = "inclusive",
    Independent = "independent",
    Indirect = "indirect",
    Induction = "induction",
    Inductor = "inductor",
    Init = "init",
    InitComplete = "init_complete",
    Initializer = "initializer",
    Inline = "inline",
    Inout = "inout",
    Inoutset = "inoutset",
    Inscan = "inscan",
    Int = "int",
    Integer = "integer",
    Intel = "intel",
    Interchange = "interchange",
    Interchanged = "interchanged",
    Interop = "interop",
    Intratile = "intratile",
    InvokedByFptr = "invoked_by_fptr",
    Ior = "ior",
    IsDevicePtr = "is_device_ptr",
    Isa = "isa",
    Iteration = "iteration",
    Iterator = "iterator",
    Kernels = "kernels",
    Kind = "kind",
    Lastprivate = "lastprivate",
    Le = "le",
    Len = "len",
    Length = "length",
    Linear = "linear",
    Link = "link",
    Llvm = "llvm",
    Local = "local",
    Logical = "logical",
    Long = "long",
    Loop = "loop",
    Looprange = "looprange",
    Lt = "lt",
    Map = "map",
    Mapper = "mapper",
    Masked = "masked",
    Master = "master",
    Match = "match",
    Max = "max",
    Memscope = "memscope",
    Memspace = "memspace",
    Mergeable = "mergeable",
    Message = "message",
    Metadirective = "metadirective",
    Min = "min",
    Monotonic = "monotonic",
    Multicore = "multicore",
    Mutable = "mutable",
    Mutexinoutset = "mutexinoutset",
    Namespace = "namespace",
    Ne = "ne",
    NeedDeviceAddr = "need_device_addr",
    NeedDevicePtr = "need_device_ptr",
    Neqv = "neqv",
    New = "new",
    NoCreate = "no_create",
    NoOpenmp = "no_openmp",
    NoOpenmpConstructs = "no_openmp_constructs",
    NoOpenmpRoutines = "no_openmp_routines",
    NoParallelism = "no_parallelism",
    Nocontext = "nocontext",
    Noexcept = "noexcept",
    Nogroup = "nogroup",
    Nohost = "nohost",
    None = "none",
    Nonmonotonic = "nonmonotonic",
    Nontemporal = "nontemporal",
    Not = "not",
    NotEq = "not_eq",
    Nothing = "nothing",
    Notinbranch = "notinbranch",
    Novariants = "novariants",
    Nowait = "nowait",
    Nullptr = "nullptr",
    Num = "num",
    NumGangs = "num_gangs",
    NumTasks = "num_tasks",
    NumTeams = "num_teams",
    NumThreads = "num_threads",
    NumWorkers = "num_workers",
    Nvidia = "nvidia",
    Offsets = "offsets",
    Omp = "omp",
    OmpAllMemory = "omp_all_memory",
    OmpCgroupMemAlloc = "omp_cgroup_mem_alloc",
    OmpConstMemAlloc = "omp_const_mem_alloc",
    OmpConstMemSpace = "omp_const_mem_space",
    OmpCurIteration = "omp_cur_iteration",
    OmpDefaultMemAlloc = "omp_default_mem_alloc",
    OmpDefaultMemSpace = "omp_default_mem_space",
    OmpExport = "omp_export",
    OmpFill = "omp_fill",
    OmpHighBwMemAlloc = "omp_high_bw_mem_alloc",
    OmpHighBwMemSpace = "omp_high_bw_mem_space",
    OmpImpex = "omp_impex",
    OmpImport = "omp_import",
    OmpLargeCapMemAlloc = "omp_large_cap_mem_alloc",
    OmpLargeCapMemSpace = "omp_large_cap_mem_space",
    OmpLowLatMemAlloc = "omp_low_lat_mem_alloc",
    OmpLowLatMemSpace = "omp_low_lat_mem_space",
    OmpNotImpex = "omp_not_impex",
    OmpNullAllocator = "omp_null_allocator",
    OmpOut = "omp_out",
    OmpPool = "omp_pool",
    OmpPriv = "omp_priv",
    OmpPteamMemAlloc = "omp_pteam_mem_alloc",
    OmpTeam = "omp_team",
    OmpThreadMemAlloc = "omp_thread_mem_alloc",
    OmpVar = "omp_var",
    Operator = "operator",
    Or = "or",
    OrEq = "or_eq",
    Order = "order",
    Ordered = "ordered",
    Original = "original",
    Otherwise = "otherwise",
    Out = "out",
    Parallel = "parallel",
    Partial = "partial",
    Pcopy = "pcopy",
    Pcopyin = "pcopyin",
    Pcopyout = "pcopyout",
    Pcreate = "pcreate",
    Permutation = "permutation",
    Pgi = "pgi",
    Point = "point",
    Pointer = "pointer",
    Pragma = "pragma",
    Precision = "precision",
    PreferType = "prefer_type",
    Present = "present",
    PresentOrCopy = "present_or_copy",
    PresentOrCopyin = "present_or_copyin",
    PresentOrCopyout = "present_or_copyout",
    PresentOrCreate = "present_or_create",
    Primary = "primary",
    Priority = "priority",
    Private = "private",
    ProcBind = "proc_bind",
    Protected = "protected",
    Public = "public",
    Queues = "queues",
    Read = "read",
    Readonly = "readonly",
    Real = "real",
    Reduction = "reduction",
    Ref = "ref",
    RefPtee = "ref_ptee",
    RefPtr = "ref_ptr",
    RefPtrPtee = "ref_ptr_ptee",
    Register = "register",
    ReinterpretCast = "reinterpret_cast",
    Relaxed = "relaxed",
    Release = "release",
    Replayable = "replayable",
    ReplayableExpression = "replayable_expression",
    Reproducible = "reproducible",
    Required = "required",
    Requires = "requires",
    Restrict = "restrict",
    Return = "return",
    Reverse = "reverse",
    ReverseOffload = "reverse_offload",
    Reversed = "reversed",
    Routine = "routine",
    Runtime = "runtime",
    Safelen = "safelen",
    Safesync = "safesync",
    Saved = "saved",
    Scalar = "scalar",
    Scan = "scan",
    Schedule = "schedule",
    Scope = "scope",
    Score = "score",
    Section = "section",
    Sections = "sections",
    SelfWord = "self",
    SelfMaps = "self_maps",
    Seq = "seq",
    SeqCst = "seq_cst",
    Serial = "serial",
    Set = "set",
    Severity = "severity",
    Shared = "shared",
    Sharing = "sharing",
    Short = "short",
    Shutdown = "shutdown",
    Signed = "signed",
    Simd = "simd",
    Simdlen = "simdlen",
    Single = "single",
    Sink = "sink",
    Sizeof = "sizeof",
    Sizes = "sizes",
    Source = "source",
    Split = "split",
    Spread = "spread",
    Static = "static",
    StaticAssert = "static_assert",
    StaticCast = "static_cast",
    Step = "step",
    Storage = "storage",
    Strict = "strict",
    Stripe = "stripe",
    Struct = "struct",
    Switch = "switch",
    Target = "target",
    TargetData = "target_data",
    TargetDevice = "target_device",
    TargetEnterData = "target_enter_data",
    TargetExitData = "target_exit_data",
    TargetUpdate = "target_update",
    Targetsync = "targetsync",
    Task = "task",
    TaskIteration = "task_iteration",
    TaskReduction = "task_reduction",
    Taskgraph = "taskgraph",
    Taskgroup = "taskgroup",
    Taskloop = "taskloop",
    Taskwait = "taskwait",
    Taskyield = "taskyield",
    Teams = "teams",
    Template = "template",
    This = "this",
    Thread = "thread",
    ThreadLimit = "thread_limit",
    ThreadLocal = "thread_local",
    Threadprivate = "threadprivate",
    Threads = "threads",
    Threadset = "threadset",
    Throw = "throw",
    Ti = "ti",
    Tile = "tile",
    To = "to",
    Tofrom = "tofrom",
    Traits = "traits",
    Transparent = "transparent",
    True = "true",
    Try = "try",
    Type = "type",
    Typedef = "typedef",
    Typeid = "typeid",
    Typename = "typename",
    Typeof = "typeof",
    TypeofUnqual = "typeof_unqual",
    Uid = "uid",
    Unconstrained = "unconstrained",
    UnifiedAddress = "unified_address",
    UnifiedSharedMemory = "unified_shared_memory",
    Uniform = "uniform",
    Union = "union",
    Unroll = "unroll",
    UnrollFactor = "unroll_factor",
    Unrolled = "unrolled",
    Unsigned = "unsigned",
    Untied = "untied",
    Update = "update",
    Use = "use",
    UseDevice = "use_device",
    UseDeviceAddr = "use_device_addr",
    UseDevicePtr = "use_device_ptr",
    UseSemantics = "use_semantics",
    User = "user",
    UsesAllocators = "uses_allocators",
    Using = "using",
    Uval = "uval",
    Val = "val",
    Variant = "variant",
    Vector = "vector",
    VectorLength = "vector_length",
    Vendor = "vendor",
    Virtual = "virtual",
    Void = "void",
    Volatile = "volatile",
    Wait = "wait",
    Warning = "warning",
    WcharT = "wchar_t",
    Weak = "weak",
    When = "when",
    While = "while",
    Width = "width",
    Workdistribute = "workdistribute",
    Worker = "worker",
    Workshare = "workshare",
    Write = "write",
    Xor = "xor",
    XorEq = "xor_eq",
    Zero = "zero",
}

impl Keyword {
    /// The words of a directive name that OpenMP 6.0 writes with underscores.
    pub(crate) const fn joined_words(self) -> Option<&'static [Self]> {
        use Keyword as K;

        Some(match self {
            K::CancellationPoint => &[K::Cancellation, K::Point],
            K::DeclareInduction => &[K::Declare, K::Induction],
            K::DeclareMapper => &[K::Declare, K::Mapper],
            K::DeclareReduction => &[K::Declare, K::Reduction],
            K::DeclareSimd => &[K::Declare, K::Simd],
            K::DeclareTarget => &[K::Declare, K::Target],
            K::DeclareVariant => &[K::Declare, K::Variant],
            K::TaskIteration => &[K::Task, K::Iteration],
            K::TargetData => &[K::Target, K::Data],
            K::TargetEnterData => &[K::Target, K::Enter, K::Data],
            K::TargetExitData => &[K::Target, K::Exit, K::Data],
            K::TargetUpdate => &[K::Target, K::Update],
            _ => return None,
        })
    }

    /// Splits a word of Fortran that joins several of `parts`, as in
    /// `paralleldo`.
    pub(crate) fn split(text: &str, parts: &[Self]) -> Option<Vec<Self>> {
        if text.is_empty() {
            return Some(Vec::new());
        }
        let mut starts: Vec<_> = parts
            .iter()
            .copied()
            .filter(|part| text.starts_with(part.as_str()))
            .collect();
        starts.sort_by_key(|part| std::cmp::Reverse(part.as_str().len()));
        starts.into_iter().find_map(|part| {
            let mut words = Self::split(&text[part.as_str().len()..], parts)?;
            words.insert(0, part);
            Some(words)
        })
    }

    /// The word that a text says in whatever case
    pub(crate) fn from_text_of_any_case(text: &str) -> Option<Self> {
        Self::from_text(&text.to_ascii_lowercase())
    }

    /// Does the same as [`Self::from_text`] at compile time.
    pub(crate) const fn find(text: &str) -> Option<Self> {
        Self::find_bytes(text.as_bytes(), 0, text.len())
    }

    const fn find_bytes(bytes: &[u8], start: usize, end: usize) -> Option<Self> {
        let mut candidate = 0;
        while candidate < Self::ALL.len() {
            let text = Self::ALL[candidate].as_str().as_bytes();
            if text.len() == end - start {
                let mut index = 0;
                while index < text.len() && text[index] == bytes[start + index] {
                    index += 1;
                }
                if index == text.len() {
                    return Some(Self::ALL[candidate]);
                }
            }
            candidate += 1;
        }
        None
    }

    /// Whether the word is an extension that every C and C++ compiler has.
    const fn is_gnu(self) -> bool {
        matches!(
            self,
            Self::GnuAlignof
                | Self::GnuAlignofUnderscored
                | Self::GnuInt128
                | Self::GnuRestrict
                | Self::GnuRestrictUnderscored
                | Self::GnuTypeof
                | Self::GnuTypeofUnderscored
        )
    }

    /// Whether the host language reserves the word, so that nothing can have it
    /// as its name.
    #[must_use]
    pub fn is_reserved(self, profile: HostLanguageProfile) -> bool {
        use Keyword as K;

        match profile {
            HostLanguageProfile::Fortran(_) => false,
            HostLanguageProfile::C(_) | HostLanguageProfile::Cpp(_) if self.is_gnu() => true,
            HostLanguageProfile::C(standard) => match self {
                K::Auto
                | K::Break
                | K::Case
                | K::Char
                | K::Const
                | K::Continue
                | K::Default
                | K::Do
                | K::Double
                | K::Else
                | K::Enum
                | K::Extern
                | K::Float
                | K::For
                | K::Goto
                | K::If
                | K::Int
                | K::Long
                | K::Register
                | K::Return
                | K::Short
                | K::Signed
                | K::Sizeof
                | K::Static
                | K::Struct
                | K::Switch
                | K::Typedef
                | K::Union
                | K::Unsigned
                | K::Void
                | K::Volatile
                | K::While => true,
                K::Inline | K::Restrict | K::CBool | K::CComplex | K::CImaginary => {
                    standard >= CStandard::C99
                }
                K::CAlignas
                | K::CAlignof
                | K::CAtomic
                | K::CGeneric
                | K::CNoreturn
                | K::CStaticAssert
                | K::CThreadLocal => standard >= CStandard::C11,
                K::Alignas
                | K::Alignof
                | K::Bool
                | K::Constexpr
                | K::StaticAssert
                | K::ThreadLocal
                | K::Typeof
                | K::TypeofUnqual
                | K::CBitInt
                | K::CDecimal128
                | K::CDecimal32
                | K::CDecimal64 => standard >= CStandard::C23,
                _ => false,
            },
            HostLanguageProfile::Cpp(standard) => match self {
                K::Asm
                | K::Auto
                | K::Bool
                | K::Break
                | K::Case
                | K::Catch
                | K::Char
                | K::Class
                | K::Const
                | K::ConstCast
                | K::Continue
                | K::Default
                | K::Delete
                | K::Do
                | K::Double
                | K::DynamicCast
                | K::Else
                | K::Enum
                | K::Explicit
                | K::Export
                | K::Extern
                | K::Float
                | K::For
                | K::Friend
                | K::Goto
                | K::If
                | K::Inline
                | K::Int
                | K::Long
                | K::Mutable
                | K::Namespace
                | K::New
                | K::Operator
                | K::Private
                | K::Protected
                | K::Public
                | K::Register
                | K::ReinterpretCast
                | K::Return
                | K::Short
                | K::Signed
                | K::Sizeof
                | K::Static
                | K::StaticCast
                | K::Struct
                | K::Switch
                | K::Template
                | K::This
                | K::Throw
                | K::Try
                | K::Typedef
                | K::Typeid
                | K::Typename
                | K::Union
                | K::Unsigned
                | K::Using
                | K::Virtual
                | K::Void
                | K::Volatile
                | K::WcharT
                | K::While => true,
                K::Alignas
                | K::Alignof
                | K::Char16T
                | K::Char32T
                | K::Constexpr
                | K::Decltype
                | K::Noexcept
                | K::StaticAssert
                | K::ThreadLocal => standard >= CppStandard::Cpp11,
                K::Char8T
                | K::CoAwait
                | K::CoReturn
                | K::CoYield
                | K::Concept
                | K::Consteval
                | K::Constinit
                | K::Requires => standard >= CppStandard::Cpp20,
                _ => false,
            },
        }
    }
}

/// The keywords of a name with several words, such as a directive's.
///
/// The tables of directives hold their names as text. This runs at compile time
/// and refuses a name with an unknown word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Words {
    words: [Keyword; Self::MAX],
    count: usize,
}

impl Words {
    pub(crate) const MAX: usize = 8;

    pub(crate) const fn new(name: &str) -> Self {
        let bytes = name.as_bytes();
        let mut result = Self {
            words: [Keyword::ALL[0]; Self::MAX],
            count: 0,
        };
        let mut start = 0;
        while start < bytes.len() {
            let mut end = start;
            while end < bytes.len() && bytes[end] != b' ' {
                end += 1;
            }
            let Some(word) = Keyword::find_bytes(bytes, start, end) else {
                panic!("a name has an unknown word")
            };
            result.words[result.count] = word;
            result.count += 1;
            start = end + 1;
        }
        result
    }

    pub(crate) fn as_slice(&self) -> &[Keyword] {
        &self.words[..self.count]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_keyword_is_found_by_its_text() {
        for &keyword in Keyword::ALL {
            assert_eq!(Keyword::from_text(keyword.as_str()), Some(keyword));
        }
        assert_eq!(Keyword::from_text("Parallel"), None);
        assert_eq!(Keyword::from_text(""), None);
    }

    #[test]
    fn reserved_words_depend_on_the_standard() {
        let c = HostLanguageProfile::C;
        assert!(Keyword::For.is_reserved(c(CStandard::C89)));
        assert!(!Keyword::Typeof.is_reserved(c(CStandard::C18)));
        assert!(Keyword::Typeof.is_reserved(c(CStandard::C23)));
        assert!(!Keyword::Private.is_reserved(c(CStandard::C23)));
        assert!(Keyword::Private.is_reserved(HostLanguageProfile::Cpp(CppStandard::Cpp98)));
    }

    #[test]
    fn names_consist_of_words() {
        const NAME: Words = Words::new("target teams distribute parallel for simd");
        assert_eq!(
            NAME.as_slice(),
            [
                Keyword::Target,
                Keyword::Teams,
                Keyword::Distribute,
                Keyword::Parallel,
                Keyword::For,
                Keyword::Simd
            ]
        );
    }

    #[test]
    fn joined_words_are_split() {
        let parts = [
            Keyword::Do,
            Keyword::Masked,
            Keyword::Simd,
            Keyword::Task,
            Keyword::Taskloop,
        ];
        assert_eq!(
            Keyword::split("maskedtaskloopsimd", &parts),
            Some(vec![Keyword::Masked, Keyword::Taskloop, Keyword::Simd])
        );
        assert_eq!(
            Keyword::split("dosimd", &parts),
            Some(vec![Keyword::Do, Keyword::Simd])
        );
        assert_eq!(Keyword::split("dosims", &parts), None);
    }
}
