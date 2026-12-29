//! Strict, typed host-language expression syntax.
//!
//! This module intentionally has no opaque-expression escape hatch.  A parse
//! either produces a fully classified syntax tree or reports the first token
//! that is outside the implemented grammar.

#![forbid(unsafe_code)]

mod ast;
mod lexer;
pub(crate) mod parser;
mod render;
mod render_types;
mod types;

pub use ast::*;
pub use lexer::{LexError, LexErrorKind, Lexer, Token, TokenKind, Word};
pub use parser::{
    ParseError, ParseErrorKind, TypeError, parse_expression, parse_expression_with_profile,
};
pub use render::CanonicalDisplay;
pub use types::*;
