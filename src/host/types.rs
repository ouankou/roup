//! Types of the host language as trees.
//!
//! The parser turns C's declarators inside out: `int (*)[4]` is a pointer to
//! an array. Names are not looked up, so a type can still name something that
//! is no type; [`super::TypeOrExpression`] keeps both readings where the host
//! language needs that lookup to tell them apart.

use crate::source::Span;
use crate::version::{HostLanguage, HostLanguageProfile};

use super::{Expr, Identifier, QualifiedName, TypeOrExpression};

/// A type that a directive or an expression names.
#[derive(Debug, Clone)]
pub struct TypeName {
    span: Span,
    profile: HostLanguageProfile,
    kind: TypeNameKind,
}

/// The tree of a type. Its variant always fits the language of the profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeNameKind {
    /// A type of C or C++.
    C(CType),
    Fortran(FortranType),
}

impl TypeName {
    pub(super) const fn new(span: Span, profile: HostLanguageProfile, kind: TypeNameKind) -> Self {
        Self {
            span,
            profile,
            kind,
        }
    }

    #[must_use]
    pub const fn span(&self) -> Span {
        self.span
    }

    #[must_use]
    pub const fn profile(&self) -> HostLanguageProfile {
        self.profile
    }

    #[must_use]
    pub const fn language(&self) -> HostLanguage {
        self.profile.language()
    }

    #[must_use]
    pub const fn kind(&self) -> &TypeNameKind {
        &self.kind
    }

    /// The type of C or C++, if it is one.
    #[must_use]
    pub const fn c_type(&self) -> Option<&CType> {
        match &self.kind {
            TypeNameKind::C(c_type) => Some(c_type),
            TypeNameKind::Fortran(_) => None,
        }
    }

    /// `T &`: a cast to such a type is an lvalue.
    #[must_use]
    pub fn is_lvalue_reference(&self) -> bool {
        matches!(
            self.c_type(),
            Some(CType {
                kind: CTypeKind::Reference {
                    is_rvalue: false,
                    ..
                },
                ..
            })
        )
    }

    /// Whether only the declaration of a name tells if the type is a reference
    #[must_use]
    pub fn can_name_reference(&self) -> bool {
        self.language() == HostLanguage::Cpp
            && matches!(
                self.c_type(),
                Some(CType {
                    kind: CTypeKind::Named { keyword: None, .. }
                        | CTypeKind::Named {
                            keyword: Some(CTypeKeyword::Typename),
                            ..
                        }
                        | CTypeKind::Typeof { .. }
                        | CTypeKind::Decltype(_),
                    ..
                })
            )
    }
}

/// Where a type is written is no part of it.
impl PartialEq for TypeName {
    fn eq(&self, other: &Self) -> bool {
        self.profile == other.profile && self.kind == other.kind
    }
}

impl Eq for TypeName {}

/// A type of C or C++ with its qualifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CType {
    pub qualifiers: CQualifiers,
    pub kind: CTypeKind,
}

impl From<CTypeKind> for CType {
    fn from(kind: CTypeKind) -> Self {
        Self {
            qualifiers: CQualifiers::default(),
            kind,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CQualifiers {
    pub is_const: bool,
    pub is_volatile: bool,
    pub is_restrict: bool,
    /// `_Atomic T` and `_Atomic(T)` are the same type.
    pub is_atomic: bool,
}

impl CQualifiers {
    #[must_use]
    pub const fn is_empty(self) -> bool {
        !(self.is_const || self.is_volatile || self.is_restrict || self.is_atomic)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CTypeKind {
    Fundamental(FundamentalType),
    /// `double _Complex`
    ComplexNumber(FundamentalType),
    /// `double _Imaginary`
    ImaginaryNumber(FundamentalType),
    /// `unsigned _BitInt(width)`
    BitInt {
        is_unsigned: bool,
        width: Box<Expr>,
    },
    /// `T`, `struct S`, `typename T::type`
    Named {
        keyword: Option<CTypeKeyword>,
        name: QualifiedName,
    },
    Typeof {
        operator: TypeofOperator,
        operand: Box<TypeOrExpression>,
    },
    Decltype(Box<Expr>),
    Pointer(Box<CType>),
    /// `pointee class::*`
    MemberPointer {
        class: QualifiedName,
        pointee: Box<CType>,
    },
    Reference {
        is_rvalue: bool,
        referent: Box<CType>,
    },
    Array {
        element: Box<CType>,
        bound: CArrayBound,
    },
    Function(Box<CFunctionType>),
}

/// The types that keywords alone name. `signed int` and `int` are the same one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FundamentalType {
    Void,
    Bool,
    Char,
    SignedChar,
    UnsignedChar,
    WcharT,
    Char8,
    Char16,
    Char32,
    Short,
    UnsignedShort,
    Int,
    UnsignedInt,
    Long,
    UnsignedLong,
    LongLong,
    UnsignedLongLong,
    Int128,
    UnsignedInt128,
    Float,
    Double,
    LongDouble,
    Decimal32,
    Decimal64,
    Decimal128,
}

/// The keyword that introduces the name of a type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CTypeKeyword {
    Struct,
    Union,
    Enum,
    Class,
    Typename,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypeofOperator {
    Typeof,
    TypeofUnqual,
    /// `__typeof__`, which every standard has as an extension
    GnuTypeof,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CArrayBound {
    /// `T[]`
    Unspecified,
    /// `T[*]`, a variable length in a prototype
    Star,
    Expression(Box<Expr>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CFunctionType {
    pub result: CType,
    pub parameters: CParameters,
    /// The qualifiers after the parameters of a member function
    pub qualifiers: CQualifiers,
    pub reference: Option<CReferenceQualifier>,
    pub exceptions: CExceptionSpecification,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CParameters {
    /// `()` before C23 says nothing about the parameters.
    Unspecified,
    /// `(void)` and C++'s `()` are an empty list.
    List {
        parameters: Vec<CParameter>,
        is_variadic: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CParameter {
    pub parameter_type: CType,
    pub name: Option<Identifier>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CReferenceQualifier {
    /// `&`
    Lvalue,
    /// `&&`
    Rvalue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CExceptionSpecification {
    Unspecified,
    Noexcept,
    /// `noexcept(condition)`
    NoexceptIf(Box<Expr>),
}

/// A type of Fortran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FortranType {
    Numeric {
        base: FortranNumericType,
        kind: FortranKindSelector,
    },
    DoublePrecision,
    DoubleComplex,
    Character {
        length: FortranCharacterLength,
        kind: Option<Box<Expr>>,
    },
    Derived {
        specifier: FortranTypeSpecifier,
        name: Identifier,
        parameters: Vec<FortranTypeParameter>,
    },
    /// `type(*)`
    Assumed,
    /// `class(*)`
    UnlimitedPolymorphic,
}

/// The intrinsic types that only have a kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FortranNumericType {
    Integer,
    Real,
    Complex,
    Logical,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FortranKindSelector {
    Default,
    /// `(kind=value)`
    Kind(Box<Expr>),
    /// `*size`
    Bytes(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FortranCharacterLength {
    Default,
    /// `(len=value)`
    Selector(FortranTypeParameterValue),
    /// `*value`, the form of Fortran 77
    Star(FortranTypeParameterValue),
}

/// How a derived type is named: OpenMP also takes the bare name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FortranTypeSpecifier {
    Bare,
    /// `type(name)`
    Type,
    /// `class(name)`
    Class,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FortranTypeParameter {
    pub name: Option<Identifier>,
    pub value: FortranTypeParameterValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FortranTypeParameterValue {
    Expression(Box<Expr>),
    /// `*`
    Assumed,
    /// `:`
    Deferred,
}
