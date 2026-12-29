//! The functions that C calls, and all unsafe code of the project

use std::ffi::{c_char, c_uint};
use std::slice;

use crate::{Answer, CParseResult, ParseResult, Request};

/// Parses an OpenMP directive.
///
/// # Safety
///
/// `source` points to `length` bytes, and `version` is null or points to a
/// value. They need to stay valid only during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roup_parse_openmp(
    source: *const c_char,
    length: usize,
    host: c_uint,
    source_form: c_uint,
    version: *const c_uint,
) -> *const CParseResult {
    // SAFETY: The caller keeps the same promise.
    let request = unsafe { Request::from_c(source, length, host, source_form, version) };
    give_to_c(&request.parse_openmp().into())
}

/// Parses an OpenACC directive.
///
/// # Safety
///
/// The same as for [`roup_parse_openmp`]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roup_parse_openacc(
    source: *const c_char,
    length: usize,
    host: c_uint,
    source_form: c_uint,
    version: *const c_uint,
) -> *const CParseResult {
    // SAFETY: The caller keeps the same promise.
    let request = unsafe { Request::from_c(source, length, host, source_form, version) };
    give_to_c(&request.parse_openacc().into())
}

/// Frees a result and everything that it points to. Nothing happens for null.
///
/// # Safety
///
/// `result` is null or comes from one of the functions above, and it is freed
/// only once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roup_free(result: *const CParseResult) {
    if !result.is_null() {
        // SAFETY: The result is the first field of an answer from `give_to_c`.
        drop(unsafe { Box::from_raw(result.cast_mut().cast::<Answer>()) });
    }
}

fn give_to_c(result: &ParseResult) -> *const CParseResult {
    Box::into_raw(Box::new(Answer::new(result))).cast()
}

impl<'source> Request<'source> {
    /// # Safety
    ///
    /// `source` points to `length` bytes, and `version` is null or points to a
    /// value.
    unsafe fn from_c(
        source: *const c_char,
        length: usize,
        host: c_uint,
        source_form: c_uint,
        version: *const c_uint,
    ) -> Self {
        // An empty text may come as a null pointer.
        let source = if length == 0 {
            &[]
        } else {
            // SAFETY: The caller promises this many bytes.
            unsafe { slice::from_raw_parts(source.cast(), length) }
        };
        Self {
            source,
            host,
            source_form,
            // SAFETY: The caller promises null or a pointer to a value.
            version: unsafe { version.as_ref() }.copied(),
        }
    }
}
