//! Parses every directive of the files in `tests/corpus`.
//!
//! `tests/corpus/README.md` describes the files.
//!
//! `ROUP_UPDATE_CORPUS=1 cargo test --test corpus` records what the parsers do.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use roup::api::{OpenAccConfig, OpenMpConfig};
use roup::ast::RoupDirective;
use roup::diagnostic::Diagnostic;
use roup::version::{CStandard, CppStandard, FortranStandard, HostLanguageProfile, SourceForm};

#[derive(Clone, Copy)]
enum Dialect {
    OpenMp,
    OpenAcc,
}

#[derive(Clone, Copy)]
struct Language {
    profile: HostLanguageProfile,
    form: SourceForm,
}

impl Language {
    fn from_heading(heading: &str) -> Self {
        let (profile, form) = match heading {
            "[C]" => (HostLanguageProfile::C(CStandard::C23), SourceForm::Pragma),
            "[C++]" => (
                HostLanguageProfile::Cpp(CppStandard::Cpp23),
                SourceForm::Pragma,
            ),
            "[Fortran, free form]" => (
                HostLanguageProfile::Fortran(FortranStandard::Fortran2023),
                SourceForm::FortranFree,
            ),
            "[Fortran, fixed form]" => (
                HostLanguageProfile::Fortran(FortranStandard::Fortran2023),
                SourceForm::FortranFixed,
            ),
            _ => panic!("unknown heading {heading}"),
        };
        Self { profile, form }
    }
}

fn parse(
    dialect: Dialect,
    language: Language,
    extensions: bool,
    source: &str,
) -> Result<RoupDirective, Diagnostic> {
    match dialect {
        Dialect::OpenMp => {
            let mut config = OpenMpConfig::new(language.profile, language.form)?;
            if extensions {
                config = config.with_ompparser_extensions();
            }
            let directive = config.parser().parse(source)?;
            Ok(RoupDirective::OpenMp(Box::new(directive.into_directive())))
        }
        Dialect::OpenAcc => {
            let mut config = OpenAccConfig::new(language.profile, language.form)?;
            if extensions {
                config = config.with_accparser_extensions();
            }
            let directive = config.parser().parse(source)?;
            Ok(RoupDirective::OpenAcc(Box::new(directive.into_directive())))
        }
    }
}

/// The text of a directive without its sentinel.
fn text(directive: &RoupDirective) -> String {
    match directive {
        RoupDirective::OpenMp(directive) => directive.to_string(),
        RoupDirective::OpenAcc(directive) => directive.to_string(),
    }
}

fn same_tree(left: &RoupDirective, right: &RoupDirective) -> bool {
    match (left, right) {
        (RoupDirective::OpenMp(left), RoupDirective::OpenMp(right)) => left == right,
        (RoupDirective::OpenAcc(left), RoupDirective::OpenAcc(right)) => left == right,
        _ => false,
    }
}

/// Splits `#pragma omp parallel` behind `omp` and `!$omp parallel` likewise.
fn split_sentinel(source: &str) -> (&str, &str) {
    let start = source
        .find('$')
        .map_or("#pragma".len(), |dollar| dollar + 1);
    let word = source.len() - source[start..].trim_start().len();
    let end = source[word..]
        .find(|character: char| !character.is_alphanumeric())
        .map_or(source.len(), |length| word + length);
    source.split_at(end)
}

/// Leaves out the spaces that don't separate words.
fn without_spaces(text: &str, language: Language) -> String {
    let is_word = |character: char| character.is_alphanumeric() || character == '_';
    let mut result = String::new();
    let mut space = false;
    for character in text.trim().chars() {
        if character.is_whitespace() {
            space = true;
            continue;
        }
        if space && is_word(character) && result.ends_with(is_word) {
            result.push(' ');
        }
        space = false;
        result.push(character);
    }
    if language.form == SourceForm::Pragma {
        result
    } else {
        result.to_ascii_lowercase()
    }
}

/// What the parsers make of a directive, as in the files of the corpus.
fn describe(
    dialect: Dialect,
    language: Language,
    source: &str,
    failures: &mut Vec<String>,
) -> String {
    let mut result = String::new();
    let (sentinel, body) = split_sentinel(source);
    let mut accepted = |extensions: bool, directive: &RoupDirective| {
        let written = text(directive);
        match parse(
            dialect,
            language,
            extensions,
            &format!("{sentinel} {written}"),
        ) {
            Ok(again) if same_tree(directive, &again) && text(&again) == written => {}
            Ok(again) => failures.push(format!(
                "{source}\n  written as {written}\n  read again as {}",
                text(&again)
            )),
            Err(error) => failures.push(format!("{source}\n  written as {written}\n  {error}")),
        }
        written
    };
    match parse(dialect, language, false, source) {
        Ok(directive) => {
            let written = accepted(false, &directive);
            if without_spaces(&written, language) != without_spaces(body, language) {
                writeln!(result, "  = {written}").unwrap();
            }
            match parse(dialect, language, true, source) {
                Ok(extended) if same_tree(&directive, &extended) => {}
                Ok(extended) => writeln!(result, "  + {}", text(&extended)).unwrap(),
                Err(error) => writeln!(result, "  + ! {:?}", error.code()).unwrap(),
            }
        }
        Err(error) => {
            writeln!(result, "  ! {:?}", error.code()).unwrap();
            if let Ok(directive) = parse(dialect, language, true, source) {
                let written = accepted(true, &directive);
                writeln!(result, "  + {written}").unwrap();
            }
        }
    }
    result
}

fn check(dialect: Dialect, name: &str, count: usize) {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/corpus")
        .join(name);
    let expected = std::fs::read_to_string(&path).unwrap();
    let mut language = None;
    let mut actual = String::new();
    let mut failures = Vec::new();
    let mut directives = 0;
    for line in expected.lines() {
        if line.starts_with("  ") {
            continue;
        }
        writeln!(actual, "{line}").unwrap();
        if line.starts_with('[') {
            language = Some(Language::from_heading(line));
        } else {
            let language = language.expect("the first line names a language");
            actual += &describe(dialect, language, line, &mut failures);
            directives += 1;
        }
    }
    assert_eq!(directives, count, "directives in {}", path.display());
    if std::env::var_os("ROUP_UPDATE_CORPUS").is_some() {
        std::fs::write(&path, &actual).unwrap();
    } else {
        for (expected, actual) in expected.lines().zip(actual.lines()) {
            assert_eq!(expected, actual, "in {}", path.display());
        }
        assert_eq!(expected.lines().count(), actual.lines().count());
    }
    assert!(
        failures.is_empty(),
        "{} directives of {name} aren't the same when read again:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn openmp_directives_of_every_kind() {
    check(Dialect::OpenMp, "openmp-builtin.txt", 1623);
}

#[test]
fn openmp_validation_and_verification() {
    check(Dialect::OpenMp, "openmp-vv.txt", 1674);
}

#[test]
fn openmp_examples() {
    check(Dialect::OpenMp, "openmp-examples.txt", 1319);
}

#[test]
fn openacc_directives_of_every_kind() {
    check(Dialect::OpenAcc, "openacc-builtin.txt", 1587);
}

#[test]
fn openacc_validation_and_verification() {
    check(Dialect::OpenAcc, "openacc-vv.txt", 1195);
}

#[test]
fn openmp_contracts() {
    check(Dialect::OpenMp, "openmp-contracts.txt", 70);
}

#[test]
fn openacc_contracts() {
    check(Dialect::OpenAcc, "openacc-contracts.txt", 41);
}
