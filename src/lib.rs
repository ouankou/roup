//! A safe, strict OpenMP and OpenACC directive parser.
//!
//! The configured parsers in [`api`] return fully typed directive and clause
//! trees or one structured hard error. The default version policy accepts the
//! union of standardized historical syntax; exact policies reject only syntax
//! introduced after the selected specification version. Parsing never uses a
//! render-and-reparse path or a string-only expression fallback.
//!
//! The C interface lives in the separate `roup-capi` workspace package. This
//! crate contains no unsafe Rust and can be built and used on its own as the
//! complete parser implementation.

#![forbid(unsafe_code)]

// `#[derive(CLayout)]` writes paths that work in `roup-capi`, too.
extern crate self as roup;

pub mod api;
pub mod ast;
pub mod availability;
pub mod c_layout;
pub mod diagnostic;
pub mod feature_availability;
pub mod host;
pub mod ir;
pub mod keyword;
mod openacc_rules;
mod openmp_rules;
mod parser;
pub mod source;
pub mod validation;
pub mod version;
