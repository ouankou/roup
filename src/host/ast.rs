use crate::keyword::Keyword;
use crate::source::Span;
use std::fmt;

use super::types::TypeName;

pub use crate::version::HostLanguage;

/// A validated source-language identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Identifier(String);

impl Identifier {
    pub fn new(text: impl Into<String>) -> Result<Self, IdentifierError> {
        let text = text.into();
        let mut chars = text.chars();
        let Some(first) = chars.next() else {
            return Err(IdentifierError::Empty);
        };
        if !(first == '_' || first.is_alphabetic()) {
            return Err(IdentifierError::InvalidStart(first));
        }
        if let Some(ch) = chars.find(|ch| !(*ch == '_' || ch.is_alphanumeric())) {
            return Err(IdentifierError::InvalidContinue(ch));
        }
        Ok(Self(text))
    }

    pub(crate) fn from_lexed(text: &str) -> Self {
        Self(text.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether it is the word, although the word is not reserved.
    pub(crate) fn is(&self, word: Keyword) -> bool {
        self.0 == word.as_str()
    }
}

impl fmt::Display for Identifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentifierError {
    Empty,
    InvalidStart(char),
    InvalidContinue(char),
}

impl fmt::Display for IdentifierError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("identifier must not be empty"),
            Self::InvalidStart(character) => {
                write!(formatter, "identifier cannot start with `{character}`")
            }
            Self::InvalidContinue(character) => {
                write!(formatter, "identifier cannot contain `{character}`")
            }
        }
    }
}

impl std::error::Error for IdentifierError {}

/// A name with its scopes, such as `::ns::Trait<int>::value`. Names of C and
/// Fortran have one segment without arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualifiedName {
    pub root: NameRoot,
    pub segments: Vec<NameSegment>,
}

/// Where the lookup of a name starts
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameRoot {
    /// In the scope around it
    Local,
    /// `::name`
    Global,
    /// `decltype(expression)::name`
    Decltype(Box<Expr>),
}

impl QualifiedName {
    /// The identifier that the name consists of, if it has no scope and no
    /// template arguments.
    #[must_use]
    pub fn simple_identifier(&self) -> Option<&Identifier> {
        match self.segments.as_slice() {
            [segment] if self.root == NameRoot::Local => segment.simple_identifier(),
            _ => None,
        }
    }
}

impl From<Identifier> for QualifiedName {
    fn from(identifier: Identifier) -> Self {
        Self {
            root: NameRoot::Local,
            segments: vec![identifier.into()],
        }
    }
}

/// The part of a name between two `::`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameSegment {
    /// `template` before the identifier, as in `T::template get<0>`
    pub has_template_keyword: bool,
    pub identifier: Identifier,
    pub template_arguments: Option<Vec<TypeOrExpression>>,
}

impl NameSegment {
    /// The identifier that the segment consists of, if it has no template
    /// arguments.
    #[must_use]
    pub fn simple_identifier(&self) -> Option<&Identifier> {
        match self.template_arguments {
            None => Some(&self.identifier),
            Some(_) => None,
        }
    }
}

impl From<Identifier> for NameSegment {
    fn from(identifier: Identifier) -> Self {
        Self {
            has_template_keyword: false,
            identifier,
            template_arguments: None,
        }
    }
}

/// What `sizeof`, `typeof` and a template take: a type or an expression.
///
/// Often only the lookup of names can tell which one is there. That is the
/// task of the embedding compiler, so the tree keeps both readings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeOrExpression {
    Type(Box<TypeName>),
    Expression(Box<Expr>),
    /// The name of a type or of a value
    Name(QualifiedName),
    /// Something else with two readings: `T(U)` is a function type or a call,
    /// `T[n]` an array type or an element.
    Ambiguous {
        type_name: Box<TypeName>,
        expression: Box<Expr>,
    },
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub span: Span,
    pub kind: ExprKind,
}

impl Expr {
    pub fn new(span: Span, kind: ExprKind) -> Self {
        Self { span, kind }
    }

    /// The identifier that the expression consists of, if it is nothing else.
    #[must_use]
    pub fn simple_identifier(&self) -> Option<&Identifier> {
        match &self.kind {
            ExprKind::Name(name) => name.simple_identifier(),
            _ => None,
        }
    }

    /// The expression without the parentheses around it
    #[must_use]
    pub fn without_parentheses(&self) -> &Self {
        match &self.kind {
            ExprKind::Parenthesized(inner) => inner.without_parentheses(),
            _ => self,
        }
    }
}

/// Expression equality is structural. Source spans identify where a tree came
/// from, but they are not part of the expression's semantic shape.
impl PartialEq for Expr {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
    }
}

impl Eq for Expr {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprKind {
    Literal(Literal),
    Name(QualifiedName),
    /// The C++ `this` expression. It is never represented as an identifier.
    This,
    Sizeof(TypeOrExpression),
    /// `sizeof...(pack)`
    SizeofPack(Identifier),
    Alignof {
        operator: AlignofOperator,
        operand: TypeOrExpression,
    },
    /// `noexcept(operand)`
    Noexcept(Box<Expr>),
    /// `_Generic(controlling, T: value, default: value)`
    GenericSelection {
        controlling: Box<Expr>,
        associations: Vec<GenericAssociation>,
    },
    Parenthesized(Box<Expr>),
    /// `(T)operand` or a named cast such as `static_cast<T>(operand)`
    ///
    /// Without name lookup, `(a) - b` and `(a)(b)` can also be casts. The tree
    /// has the operator or the call there, whose left operand is a
    /// parenthesized name.
    Cast {
        style: CastStyle,
        type_name: Box<TypeName>,
        operand: Box<Expr>,
    },
    /// `T{a, b}`, or `int(value)` with a type that a keyword introduces
    ///
    /// After a mere name, parentheses are those of a call.
    Construct {
        type_name: Box<TypeName>,
        arguments: ConstructorArguments,
    },
    /// `(T){a, b}`
    CompoundLiteral {
        type_name: Box<TypeName>,
        initializer: InitializerList,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    /// A user-defined Fortran dotted operator in prefix position.
    FortranDefinedUnary {
        operator: Identifier,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// A user-defined Fortran dotted operator between two operands.
    FortranDefinedBinary {
        operator: Identifier,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Conditional {
        condition: Box<Expr>,
        then_expr: Box<Expr>,
        else_expr: Box<Expr>,
    },
    Assignment {
        op: AssignmentOp,
        target: Box<Expr>,
        value: Box<Expr>,
    },
    Call {
        callee: Box<Expr>,
        arguments: Vec<Expr>,
    },
    Subscript {
        base: Box<Expr>,
        subscript: Subscript,
    },
    Member {
        base: Box<Expr>,
        access: MemberAccess,
        member: QualifiedName,
    },
    Postfix {
        op: PostfixOp,
        operand: Box<Expr>,
    },
    /// In Fortran, `name(...)` cannot be classified as a call versus an array
    /// reference without symbol information.  Keeping the ambiguity explicit
    /// avoids guessing or falling back to text.
    FortranApply {
        designator: Box<Expr>,
        arguments: Vec<FortranArgument>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlignofOperator {
    /// `alignof` or `_Alignof`: the alignment that the type requires
    Required,
    /// `__alignof__`: the alignment that the compiler prefers for the type
    Preferred,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenericAssociation {
    /// `None` for `default`
    pub type_name: Option<TypeName>,
    pub value: Expr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CastStyle {
    /// `(T)operand`
    Parenthesized,
    Static,
    Dynamic,
    Const,
    Reinterpret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstructorArguments {
    Parenthesized(Vec<Expr>),
    Braced(InitializerList),
}

/// What follows the `=` of a declaration
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Initializer {
    Expression(Box<Expr>),
    List(InitializerList),
}

/// `{a, .member = b}`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitializerList {
    pub elements: Vec<InitializerElement>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitializerElement {
    /// The path to what the value initializes, as in `.member[2] = value`
    pub designators: Vec<Designator>,
    pub value: Initializer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Designator {
    Member(Identifier),
    Index(Box<Expr>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Literal {
    Boolean(bool),
    NullPointer,
    Integer(IntegerLiteral),
    Real(RealLiteral),
    Character(CharacterLiteral),
    String(StringLiteral),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntegerBase {
    Binary,
    Octal,
    Decimal,
    Hexadecimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CIntegerWidth {
    #[default]
    Default,
    Long,
    LongLong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CIntegerSuffix {
    pub unsigned: bool,
    pub width: CIntegerWidth,
    pub size_t: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FortranKind {
    Numeric(u32),
    Named(Identifier),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum IntegerSuffix {
    None,
    C(CIntegerSuffix),
    Fortran(FortranKind),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IntegerLiteral {
    pub base: IntegerBase,
    pub value: u128,
    pub suffix: IntegerSuffix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RealExponentKind {
    E,
    D,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RealExponent {
    pub kind: RealExponentKind,
    pub negative: bool,
    pub magnitude: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CRealSuffix {
    Float,
    Double,
    LongDouble,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RealSuffix {
    C(CRealSuffix),
    Fortran(Option<FortranKind>),
}

/// An exact decimal real literal.  The mathematical significand is
/// `coefficient * 10^-fractional_digits`; no source spelling or lossy `f64`
/// is carried into the AST.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RealLiteral {
    pub coefficient: u128,
    pub fractional_digits: u32,
    pub exponent: Option<RealExponent>,
    pub suffix: RealSuffix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CharacterEncoding {
    Ordinary,
    Utf8,
    Utf16,
    Utf32,
    Wide,
    Fortran,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CharacterLiteral {
    pub encoding: CharacterEncoding,
    /// Authoritative source-language code unit. Numeric C/C++ escapes are
    /// not Unicode scalar values and therefore remain distinct from text.
    pub code_unit: LiteralCodeUnit,
    /// Unicode projection for callers that only accept text. Numeric escapes
    /// outside Unicode use the replacement character; semantic consumers
    /// must inspect `code_unit`.
    pub value: char,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StringLiteral {
    pub encoding: CharacterEncoding,
    pub delimiter: StringDelimiter,
    /// Authoritative ordered source-language code units.
    pub code_units: Vec<LiteralCodeUnit>,
    /// Convenience Unicode projection. See [`CharacterLiteral::value`].
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LiteralCodeUnit {
    Scalar(char),
    NumericEscape {
        radix: LiteralEscapeRadix,
        value: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LiteralEscapeRadix {
    Octal,
    Hexadecimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StringDelimiter {
    SingleQuote,
    DoubleQuote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnaryOp {
    Plus,
    Minus,
    LogicalNot,
    BitwiseNot,
    Dereference,
    AddressOf,
    PreIncrement,
    PreDecrement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PostfixOp {
    Increment,
    Decrement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    /// `object.*member`
    MemberPointerDot,
    /// `pointer->*member`
    MemberPointerArrow,
    Power,
    Multiply,
    Divide,
    Remainder,
    Add,
    Subtract,
    Concatenate,
    ShiftLeft,
    ShiftRight,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
    NotEqual,
    BitwiseAnd,
    BitwiseXor,
    BitwiseOr,
    LogicalAnd,
    LogicalOr,
    LogicalEqv,
    LogicalNeqv,
    Comma,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AssignmentOp {
    Assign,
    AddAssign,
    SubtractAssign,
    MultiplyAssign,
    DivideAssign,
    RemainderAssign,
    ShiftLeftAssign,
    ShiftRightAssign,
    BitwiseAndAssign,
    BitwiseXorAssign,
    BitwiseOrAssign,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemberAccess {
    Dot,
    Arrow,
    FortranComponent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subscript {
    Index(Box<Expr>),
    Section(ArraySection),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SectionSemantics {
    /// C/C++ OpenMP array section: `lower:length[:stride]`.
    CLength,
    /// Fortran section triplet: `lower:upper[:stride]`.
    FortranUpperBound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArraySection {
    pub semantics: SectionSemantics,
    pub lower: Option<Box<Expr>>,
    pub upper_or_length: Option<Box<Expr>>,
    pub stride: Option<Box<Expr>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FortranArgument {
    Positional(Expr),
    Keyword { name: Identifier, value: Expr },
    Section(ArraySection),
}
