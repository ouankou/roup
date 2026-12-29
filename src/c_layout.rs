//! The trees of the parser with the memory layout of C.
//!
//! `#[derive(CLayout)]` gives a type a second one that C can read, without a
//! change to the first one. [`Memory`] owns the lists and everything behind
//! pointers. The conversion makes only pointers, which is safe; nothing in
//! this crate reads through one.
//!
//! [`Definitions`] describes the types of C. The crate `roup-capi` writes its
//! header from it.

use std::any::Any;
use std::collections::HashSet;
use std::ffi::c_uint;
use std::num::NonZeroU64;
use std::ptr;

pub use roup_derive::CLayout;

use crate::version::{DirectiveVersion, VersionSet};

/// A type that C can read in its own layout.
pub trait CLayout {
    /// The type for C
    type C: Copy + 'static;
    /// What a pointer to the value points to. Only a `Box`, which is a
    /// pointer already, differs from `C` here.
    type Target: Copy + 'static;

    /// Converts the value.
    fn to_c(&self, memory: &mut Memory) -> Self::C;

    /// Converts the value and gives a pointer to it.
    fn place(&self, memory: &mut Memory) -> *const Self::Target;

    /// The type in the C header
    fn c_type() -> CType;

    /// Defines the type and all types that it needs.
    fn define(definitions: &mut Definitions);
}

/// An enum without data. C numbers its values in the order of the variants.
pub trait CEnum: Copy + 'static {
    const VALUES: &'static [Self];

    /// Reads a value that comes from C, which can be any number.
    #[must_use]
    fn from_c(number: c_uint) -> Option<Self> {
        let index = usize::try_from(number).ok()?;
        Self::VALUES.get(index).copied()
    }
}

/// Owns what the pointers in converted values point to.
#[derive(Default)]
pub struct Memory {
    blocks: Vec<Box<dyn Any>>,
}

impl Memory {
    /// Keeps the value and gives a pointer to it.
    pub fn place<T: 'static>(&mut self, value: T) -> *const T {
        self.list(vec![value]).items
    }

    fn string(&mut self, text: &str) -> CString {
        let bytes = self.list(text.as_bytes().to_vec());
        CString {
            data: bytes.items,
            length: bytes.count,
        }
    }

    fn list<T: 'static>(&mut self, items: Vec<T>) -> CList<T> {
        let list = CList {
            // Moving the vector doesn't move its items.
            items: if items.is_empty() {
                ptr::null()
            } else {
                items.as_ptr()
            },
            count: items.len(),
        };
        if !items.is_empty() {
            self.blocks.push(Box::new(items));
        }
        list
    }
}

/// A list for C
#[derive(Clone, Copy)]
#[repr(C)]
pub struct CList<T> {
    pub items: *const T,
    pub count: usize,
}

/// A string for C. No zero byte follows it.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct CString {
    pub data: *const u8,
    pub length: usize,
}

/// An integer with 128 bits for C
#[derive(Clone, Copy)]
#[repr(C)]
pub struct CUint128 {
    pub low: u64,
    pub high: u64,
}

/// A type in the C header
pub enum CType {
    Bool,
    /// A Unicode character
    Char32,
    Uint32,
    Uint64,
    Uint128,
    Size,
    String,
    /// A defined type
    Defined(&'static str),
    /// A pointer that is never null
    Pointer(Box<CType>),
    /// A pointer that is null if there is no value
    Optional(Box<CType>),
    List(Box<CType>),
    /// A type of the crate that has one field. C sees only the field.
    Wrapper {
        name: &'static str,
        field: &'static str,
        content: Box<CType>,
    },
}

/// The definition of a type for C
pub struct Definition {
    pub name: &'static str,
    pub documentation: &'static [&'static str],
    pub content: Content,
    pub size: usize,
    pub alignment: usize,
}

pub enum Content {
    Struct(Vec<Field>),
    /// An enum, or a tag and a union if a variant has fields
    Enum(Vec<Variant>),
}

pub struct Field {
    pub name: &'static str,
    pub documentation: &'static [&'static str],
    pub c_type: CType,
}

pub struct Variant {
    pub name: &'static str,
    pub documentation: &'static [&'static str],
    pub fields: Vec<Field>,
}

/// Collects definitions, each behind those that it contains.
#[derive(Default)]
pub struct Definitions {
    names: HashSet<&'static str>,
    done: Vec<Definition>,
    /// Types that stand only behind pointers. They can contain the type that
    /// is being defined, so they have to wait for it.
    waiting: Vec<fn(&mut Self)>,
}

impl Definitions {
    /// Adds a type and all types that it needs.
    pub fn add<T: CLayout>(&mut self) {
        T::define(self);
        while let Some(define) = self.waiting.pop() {
            define(self);
        }
    }

    #[must_use]
    pub fn finish(self) -> Vec<Definition> {
        self.done
    }

    /// Adds the definition of a type with the layout of `C`.
    pub fn define<C>(
        &mut self,
        name: &'static str,
        documentation: &'static [&'static str],
        content: impl FnOnce(&mut Self) -> Content,
    ) {
        if self.names.insert(name) {
            let content = content(self);
            self.done.push(Definition {
                name,
                documentation,
                content,
                size: size_of::<C>(),
                alignment: align_of::<C>(),
            });
        }
    }

    /// Adds the type of a field.
    pub fn field<T: CLayout>(
        &mut self,
        name: &'static str,
        documentation: &'static [&'static str],
    ) -> Field {
        T::define(self);
        Field {
            name,
            documentation,
            c_type: T::c_type(),
        }
    }
}

/// Implements the trait for types that C has already.
macro_rules! simple {
    ($($type:ty => $c:ty, $name:ident, |$value:ident, $memory:ident| $converted:expr;)*) => {$(
        impl CLayout for $type {
            type C = $c;
            type Target = $c;

            fn to_c(&self, $memory: &mut Memory) -> $c {
                let $value = self;
                $converted
            }

            fn place(&self, memory: &mut Memory) -> *const $c {
                let value = self.to_c(memory);
                memory.place(value)
            }

            fn c_type() -> CType {
                CType::$name
            }

            fn define(_: &mut Definitions) {}
        }
    )*};
}

simple! {
    bool => bool, Bool, |value, _memory| *value;
    char => u32, Char32, |value, _memory| u32::from(*value);
    u32 => u32, Uint32, |value, _memory| *value;
    u64 => u64, Uint64, |value, _memory| *value;
    NonZeroU64 => u64, Uint64, |value, _memory| value.get();
    u128 => CUint128, Uint128, |value, _memory| CUint128 {
        low: *value as u64,
        high: (*value >> 64) as u64,
    };
    usize => usize, Size, |value, _memory| *value;
    String => CString, String, |value, memory| memory.string(value);
    Box<str> => CString, String, |value, memory| memory.string(value);
}

/// C sees a pointer.
impl<T: CLayout> CLayout for Box<T> {
    type C = *const T::Target;
    type Target = T::Target;

    fn to_c(&self, memory: &mut Memory) -> Self::C {
        (**self).place(memory)
    }

    fn place(&self, memory: &mut Memory) -> *const Self::Target {
        (**self).place(memory)
    }

    fn c_type() -> CType {
        CType::Pointer(Box::new(T::c_type()))
    }

    fn define(definitions: &mut Definitions) {
        definitions.waiting.push(T::define);
    }
}

/// C sees a pointer, which is null if there is no value.
impl<T: CLayout> CLayout for Option<T> {
    type C = *const T::Target;
    type Target = *const T::Target;

    fn to_c(&self, memory: &mut Memory) -> Self::C {
        self.as_ref()
            .map_or(ptr::null(), |value| value.place(memory))
    }

    fn place(&self, memory: &mut Memory) -> *const Self::Target {
        let value = self.to_c(memory);
        memory.place(value)
    }

    fn c_type() -> CType {
        CType::Optional(match T::c_type() {
            CType::Pointer(target) => target,
            other => Box::new(other),
        })
    }

    fn define(definitions: &mut Definitions) {
        definitions.waiting.push(T::define);
    }
}

impl<T: CLayout> CLayout for Vec<T> {
    type C = CList<T::C>;
    type Target = CList<T::C>;

    fn to_c(&self, memory: &mut Memory) -> Self::C {
        let items = self.iter().map(|item| item.to_c(memory)).collect();
        memory.list(items)
    }

    fn place(&self, memory: &mut Memory) -> *const Self::Target {
        let value = self.to_c(memory);
        memory.place(value)
    }

    fn c_type() -> CType {
        CType::List(Box::new(T::c_type()))
    }

    fn define(definitions: &mut Definitions) {
        definitions.waiting.push(T::define);
    }
}

/// C sees a list from the oldest to the newest version.
impl<V: DirectiveVersion + CLayout> CLayout for VersionSet<V> {
    type C = CList<V::C>;
    type Target = CList<V::C>;

    fn to_c(&self, memory: &mut Memory) -> Self::C {
        self.iter().collect::<Vec<_>>().to_c(memory)
    }

    fn place(&self, memory: &mut Memory) -> *const Self::Target {
        self.iter().collect::<Vec<_>>().place(memory)
    }

    fn c_type() -> CType {
        Vec::<V>::c_type()
    }

    fn define(definitions: &mut Definitions) {
        Vec::<V>::define(definitions);
    }
}
