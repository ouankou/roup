//! Tests the C interface.
//!
//! `include/roup.h` is generated from the Rust types:
//!
//! ```bash
//! ROUP_UPDATE_HEADER=1 cargo test -p roup-capi
//! ```

use std::path::Path;
use std::{env, fs};

use roup::c_layout::{Definition, Definitions};
use roup::version::SourceForm;
use roup_capi::{HostStandard, ParseResult};

mod header;
/// Windows has no compiler with the name `cc`.
#[cfg(unix)]
mod programs;

/// The definitions of the result and of the arguments
fn definitions() -> Vec<Definition> {
    let mut definitions = Definitions::default();
    definitions.add::<ParseResult>();
    definitions.add::<HostStandard>();
    definitions.add::<SourceForm>();
    definitions.finish()
}

fn crate_directory() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn the_header_is_up_to_date() {
    let path = crate_directory().join("include/roup.h");
    let header = header::header(&definitions());
    if env::var_os("ROUP_UPDATE_HEADER").is_some() {
        fs::write(&path, &header).expect("the header can be written");
    }
    let file = fs::read_to_string(&path).expect("the header can be read");
    assert!(
        // Git can change the ends of the lines.
        file.lines().eq(header.lines()),
        "the types have changed; run ROUP_UPDATE_HEADER=1 cargo test -p roup-capi"
    );
}
