//! Writes `include/roup.h`.

use std::fmt::Write as _;

use roup::c_layout::{CType, Content, Definition, Field, Variant};
use roup::host::{HostLanguage, Lexer, TokenKind};

const START: &str = r##"/*
 * The C interface of ROUP, a parser for OpenMP and OpenACC directives.
 *
 * Generated from the Rust types; do not edit (see tests/c_interface).
 *
 *     const char text[] = "#pragma omp parallel num_threads(4)";
 *     const RoupParseResult *result =
 *         roup_parse_openmp(text, strlen(text), ROUP_HOST_STANDARD_C23,
 *                           ROUP_SOURCE_FORM_PRAGMA, NULL);
 *     if (result->error)
 *         report(&result->error->message);
 *     else
 *         translate(&result->openmp->directive);
 *     roup_free(result);
 *
 * The result is a tree of constant values:
 *
 * - A list has the number of its items and a pointer to them.
 * - A value that can be missing is a pointer, which is null then.
 * - A value of several forms has a tag and a union. The member of the union
 *   for the tag ROUP_X_SOME_FORM is `some_form`. A form without a value has no
 *   member.
 * - A member whose name would be a keyword of C or C++ ends with `_`.
 *
 * Everything in the tree belongs to the result. There is no other state, so
 * threads can parse and read at the same time.
 */
#ifndef ROUP_H
#define ROUP_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* A text in UTF-8. No zero byte follows it. */
typedef struct RoupString {
    const char *data;
    size_t length;
} RoupString;

typedef struct RoupUint128 {
    uint64_t low;
    uint64_t high;
} RoupUint128;
"##;

const END: &str = r"
/*
 * Parses one directive. The source starts with `#pragma omp` or `#pragma acc`
 * in C and C++, and with a sentinel such as `!$omp` in Fortran. It doesn't have
 * to end with a zero byte.
 *
 * If `version` is null, everything is accepted that any version of the
 * specification has. Otherwise only what this version and older ones have.
 */
const RoupParseResult *roup_parse_openmp(const char *source, size_t length,
                                         RoupHostStandard host,
                                         RoupSourceForm source_form,
                                         const RoupOpenMpVersion *version);
const RoupParseResult *roup_parse_openacc(const char *source, size_t length,
                                          RoupHostStandard host,
                                          RoupSourceForm source_form,
                                          const RoupOpenAccVersion *version);

/* Frees a result with everything in it. Nothing happens for a null pointer. */
void roup_free(const RoupParseResult *result);

#ifdef __cplusplus
}
#endif

#endif
";

pub fn header(definitions: &[Definition]) -> String {
    let mut enums = String::new();
    let mut names = String::new();
    let mut lists = Vec::new();
    let mut structs = String::new();
    for definition in definitions {
        let name = definition.name;
        match &definition.content {
            Content::Struct(fields) => {
                let _ = writeln!(names, "typedef struct Roup{name} Roup{name};");
                find_lists(fields, &mut lists);
                structs.push('\n');
                comment(&mut structs, "", definition.documentation);
                structure(&mut structs, name, fields);
            }
            Content::Enum(variants) if has_data(variants) => {
                enums.push('\n');
                enumeration(&mut enums, name, "Tag", variants);
                let _ = writeln!(names, "typedef struct Roup{name} Roup{name};");
                for variant in variants {
                    find_lists(&variant.fields, &mut lists);
                }
                tagged_union(&mut structs, definition, variants);
            }
            Content::Enum(variants) => {
                enums.push('\n');
                comment(&mut enums, "", definition.documentation);
                enumeration(&mut enums, name, "", variants);
            }
        }
    }
    let mut text = format!("{START}{enums}\n{names}");
    for (name, item) in lists {
        let _ = write!(
            text,
            "\ntypedef struct {name} {{\n    const {item} *items;\n    size_t count;\n}} {name};\n"
        );
    }
    text + &structs + END
}

pub fn has_data(variants: &[Variant]) -> bool {
    variants.iter().any(|variant| !variant.fields.is_empty())
}

/// `OmpDirective` becomes `omp_directive`.
fn snake_case(name: &str) -> String {
    let characters: Vec<_> = name.chars().collect();
    let mut result = String::new();
    for (index, character) in characters.iter().enumerate() {
        let before = index.checked_sub(1).map(|before| characters[before]);
        let starts_word = character.is_uppercase()
            && before.is_some_and(|before| {
                before != '_'
                    && (!before.is_uppercase()
                        || characters
                            .get(index + 1)
                            .is_some_and(|next| next.is_lowercase()))
            });
        if starts_word {
            result.push('_');
        }
        result.extend(character.to_lowercase());
    }
    result
}

/// The name of a member
pub fn member(name: &str) -> String {
    let name = snake_case(name);
    let is_reserved = [HostLanguage::C, HostLanguage::Cpp]
        .into_iter()
        .any(|language| match Lexer::new(&name, language).next_token() {
            Ok(token) => matches!(token.kind, TokenKind::Word(word) if word.is_reserved()),
            Err(error) => panic!("{name} is not a word: {error}"),
        });
    if is_reserved { name + "_" } else { name }
}

/// The name of a value of an enum or of a tag
pub fn constant(enumeration: &str, variant: &str) -> String {
    let (enumeration, variant) = (snake_case(enumeration), snake_case(variant));
    format!("ROUP_{enumeration}_{variant}").to_uppercase()
}

/// The type of a member, or of what a pointer or list has
pub fn type_name(c_type: &CType) -> String {
    match c_type {
        CType::Bool => "bool".into(),
        CType::Char32 | CType::Uint32 => "uint32_t".into(),
        CType::Uint64 => "uint64_t".into(),
        CType::Uint128 => "RoupUint128".into(),
        CType::Size => "size_t".into(),
        CType::String => "RoupString".into(),
        CType::Defined(name) => format!("Roup{name}"),
        CType::Pointer(target) | CType::Optional(target) => {
            format!("const {} *", type_name(target))
        }
        CType::List(item) => {
            let item = type_name(item);
            assert!(!item.contains('*'), "a list of pointers has no name");
            let name = item.strip_prefix("Roup").unwrap_or(&item);
            let name = name.strip_suffix("_t").unwrap_or(name);
            format!("Roup{}{}List", name[..1].to_uppercase(), &name[1..])
        }
        CType::Wrapper { content, .. } => type_name(content),
    }
}

/// Declares a member or a variable.
pub fn declaration(c_type: &CType, name: &str) -> String {
    let type_name = type_name(c_type);
    let space = if type_name.ends_with('*') { "" } else { " " };
    format!("{type_name}{space}{name}")
}

/// Adds the names of lists and of their items.
fn find_lists(fields: &[Field], lists: &mut Vec<(String, String)>) {
    fn find(c_type: &CType, lists: &mut Vec<(String, String)>) {
        match c_type {
            CType::List(item) => {
                let list = (type_name(c_type), type_name(item));
                if !lists.contains(&list) {
                    lists.push(list);
                }
                find(item, lists);
            }
            CType::Pointer(content) | CType::Optional(content) | CType::Wrapper { content, .. } => {
                find(content, lists)
            }
            _ => {}
        }
    }
    for field in fields {
        find(&field.c_type, lists);
    }
}

fn structure(text: &mut String, name: &str, fields: &[Field]) {
    let _ = writeln!(text, "struct Roup{name} {{");
    for field in fields {
        comment(text, "    ", field.documentation);
        let declaration = declaration(&field.c_type, &member(field.name));
        let _ = writeln!(text, "    {declaration};");
    }
    text.push_str("};\n");
}

fn enumeration(text: &mut String, name: &str, suffix: &str, variants: &[Variant]) {
    let _ = writeln!(text, "typedef enum Roup{name}{suffix} {{");
    for variant in variants {
        comment(text, "    ", variant.documentation);
        let _ = writeln!(text, "    {},", constant(name, variant.name));
    }
    let _ = writeln!(text, "}} Roup{name}{suffix};");
}

fn tagged_union(text: &mut String, definition: &Definition, variants: &[Variant]) {
    let name = definition.name;
    for variant in variants.iter().filter(|variant| variant.fields.len() > 1) {
        let variant_name = format!("{name}{}", variant.name);
        let _ = write!(
            text,
            "\ntypedef struct Roup{variant_name} Roup{variant_name};\n"
        );
        structure(text, &variant_name, &variant.fields);
    }
    text.push('\n');
    comment(text, "", definition.documentation);
    let _ = writeln!(
        text,
        "struct Roup{name} {{\n    Roup{name}Tag tag;\n    union {{"
    );
    for variant in variants {
        let member = member(variant.name);
        let _ = match variant.fields.as_slice() {
            [] => continue,
            [field] => {
                let declaration = declaration(&field.c_type, &member);
                if field.name == "0" {
                    writeln!(text, "        {declaration};")
                } else {
                    writeln!(text, "        {declaration}; /* {} */", field.name)
                }
            }
            _ => writeln!(text, "        Roup{name}{} {member};", variant.name),
        };
    }
    text.push_str("    };\n};\n");
}

/// Writes the first paragraph of a documentation.
fn comment(text: &mut String, indentation: &str, documentation: &[&str]) {
    let paragraph = documentation
        .iter()
        .map(|line| line.trim())
        .take_while(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .replace("[`", "`")
        .replace("`]", "`");
    if paragraph.is_empty() {
        return;
    }
    let width = 74 - indentation.len();
    let mut lines = vec![String::new()];
    for word in paragraph.split(' ') {
        let line = lines.last_mut().expect("there is always a line");
        if !line.is_empty() && line.len() + 1 + word.len() > width {
            lines.push(word.to_owned());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    let joined = lines.join(&format!("\n{indentation} * "));
    let _ = if lines.len() == 1 {
        writeln!(text, "{indentation}/* {joined} */")
    } else {
        writeln!(
            text,
            "{indentation}/*\n{indentation} * {joined}\n{indentation} */"
        )
    };
}
