//! Uses the C interface in programs in C and C++.
//!
//! A generated program reads the trees of all directives in `tests/corpus`
//! through the header and prints them like `{:?}` in Rust. So every field that
//! a directive uses has to arrive.

use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

use roup::api::{OpenAccConfig, OpenMpConfig};
use roup::c_layout::Definitions;
use roup::version::{HostLanguageProfile, SourceForm};
use roup_capi::{HostStandard, ParseResult};

use crate::crate_directory;

mod printer;

/// A line of the corpus with its language
struct Directive {
    is_openacc: bool,
    host: HostStandard,
    form: SourceForm,
    text: String,
}

impl Directive {
    /// The line for the program in C
    fn request(&self) -> String {
        format!(
            "{}{} {} {}\n",
            if self.is_openacc { 'c' } else { 'm' },
            self.host as u32,
            self.form as u32,
            self.text
        )
    }

    /// What the program has to print
    fn expected(&self) -> String {
        let profile = self.host.profile();
        let source = self.text.as_str();
        let result: ParseResult = if self.is_openacc {
            OpenAccConfig::new(profile, self.form)
                .and_then(|config| config.parser().parse_leniently(source))
                .into()
        } else {
            OpenMpConfig::new(profile, self.form)
                .and_then(|config| config.parser().parse_leniently(source))
                .into()
        };
        without_skipped_fields(&format!("{:?}", result), profile)
    }
}

/// Removes the fields that C doesn't see.
fn without_skipped_fields(tree: &str, profile: HostLanguageProfile) -> String {
    let mut parts = tree.split("source_id: SourceId { ");
    let mut result = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (_, rest) = part.split_once("}, ").expect("other fields follow");
        result.push_str(rest);
    }
    result.replace(&format!("profile: {profile:?}, "), "")
}

fn corpus() -> Vec<Directive> {
    let directory = crate_directory().join("../../tests/corpus");
    let mut files: Vec<PathBuf> = fs::read_dir(directory)
        .expect("the corpus can be read")
        .map(|entry| entry.expect("the corpus can be read").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "txt"))
        .collect();
    files.sort();
    let mut directives = Vec::new();
    for file in files {
        let name = file.file_name().expect("a file has a name");
        let is_openacc = name.to_string_lossy().starts_with("openacc");
        let mut language = None;
        let text = fs::read_to_string(&file).expect("the file can be read");
        for line in text.lines().filter(|line| !line.starts_with(' ')) {
            language = match line {
                "[C]" => Some((HostStandard::C23, SourceForm::Pragma)),
                "[C18]" => Some((HostStandard::C18, SourceForm::Pragma)),
                "[C++]" => Some((HostStandard::Cpp23, SourceForm::Pragma)),
                "[Fortran, free form]" => {
                    Some((HostStandard::Fortran2023, SourceForm::FortranFree))
                }
                "[Fortran, fixed form]" => {
                    Some((HostStandard::Fortran2023, SourceForm::FortranFixed))
                }
                _ => {
                    let (host, form) = language.expect("a language stands before the directives");
                    directives.push(Directive {
                        is_openacc,
                        host,
                        form,
                        text: line.to_owned(),
                    });
                    language
                }
            };
        }
    }
    directives
}

/// Builds the library, because a test has it only as a Rust library.
fn library_directory() -> PathBuf {
    let status = Command::new(env!("CARGO"))
        .args(["build", "--quiet", "--offline", "--lib"])
        .current_dir(crate_directory())
        .status()
        .expect("Cargo runs");
    assert!(status.success(), "the library does not compile");
    Path::new(env!("CARGO_TARGET_TMPDIR")).join("../debug")
}

/// Compiles a program and links it with the library.
fn compile(compiler: &[&str], source: &Path, name: &str) -> PathBuf {
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let libraries = library_directory();
    let status = Command::new(compiler[0])
        .args(&compiler[1..])
        .args(["-Wall", "-Wextra", "-Wpedantic", "-Werror", "-I"])
        .arg(crate_directory().join("include"))
        .arg(source)
        .args(["-lroup_capi", "-L"])
        .arg(&libraries)
        .arg(format!("-Wl,-rpath,{}", libraries.display()))
        .arg("-o")
        .arg(&program)
        .status()
        .expect("there is a compiler");
    assert!(status.success(), "the program does not compile");
    program
}

/// Lets the program print the directives. The second output has the variants
/// that no directive has.
fn run(program: &Path, directives: &[Directive]) -> (String, String) {
    let requests: String = directives.iter().map(Directive::request).collect();
    let mut child = Command::new(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program starts");
    let mut input = child.stdin.take().expect("the program has an input");
    let writer = thread::spawn(move || input.write_all(requests.as_bytes()));
    let output = child.wait_with_output().expect("the program ends");
    writer
        .join()
        .expect("the thread ends")
        .expect("the program reads its input");
    assert!(output.status.success(), "the program fails");
    let text = |bytes| String::from_utf8(bytes).expect("the output is UTF-8");
    (text(output.stdout), text(output.stderr))
}

/// Compares the trees that C reads with those of the parser.
fn check(compiler: &[&str], file: &str, name: &str) {
    let mut definitions = Definitions::default();
    definitions.add::<ParseResult>();
    let source = Path::new(env!("CARGO_TARGET_TMPDIR")).join(file);
    fs::write(&source, printer::printer(&definitions.finish()))
        .expect("the program can be written");
    let directives = corpus();
    let (output, unused) = run(&compile(compiler, &source, name), &directives);
    assert_eq!(output.lines().count(), directives.len());
    let mut differences = String::new();
    let mut count = 0;
    for (directive, line) in directives.iter().zip(output.lines()) {
        let expected = directive.expected();
        if expected != line {
            count += 1;
            if count <= 3 {
                let _ = writeln!(
                    differences,
                    "{}\n  Rust {expected}\n  C    {line}",
                    directive.text
                );
            }
        }
    }
    assert!(count == 0, "{count} trees differ\n{differences}");

    // A clause with a payload of its own needs no kind, and not every error is
    // one of a single directive.
    let unused: Vec<_> = unused
        .lines()
        .filter(|variant| {
            !["OmpClauseKind::", "AccClauseKind::", "DiagnosticCode::"]
                .iter()
                .any(|name| variant.starts_with(name))
        })
        .collect();
    assert!(
        unused.is_empty(),
        "no directive in tests/corpus has {}",
        unused.join(", ")
    );
}

#[test]
fn the_arguments_are_checked() {
    let source = crate_directory().join("tests/c_interface/arguments.c");
    let status = Command::new(compile(&["cc", "-std=c11"], &source, "arguments"))
        .status()
        .expect("the program starts");
    assert!(status.success(), "the program fails");
}

#[test]
fn c_reads_the_same_trees() {
    check(&["cc", "-std=c11"], "print.c", "print_c");
}

#[test]
fn cpp_reads_the_same_trees() {
    check(&["c++", "-std=c++17"], "print.cpp", "print_cpp");
}
