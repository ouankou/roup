//! Writes a C program that prints trees like `{:?}` in Rust.

use std::fmt::Write as _;

use roup::c_layout::{CType, Content, Definition, Field};

use crate::header::{constant, declaration, has_data, member, type_name};

const START: &str = r##"#include "roup.h"

#include <assert.h>
#include <stdalign.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void print_character(uint32_t character, char quote) {
    static const char special[] = "\0\t\n\r\\";
    static const char names[] = "0tnr\\";
    const char *found =
        character < 128 ? (const char *)memchr(special, (int)character, 5) : NULL;
    if (found != NULL)
        printf("\\%c", names[found - special]);
    else if (character == (uint32_t)quote)
        printf("\\%c", quote);
    else if (character < 32 || character == 127)
        printf("\\u{%x}", (unsigned)character);
    else if (character < 128)
        putchar((int)character);
    else if (character < 0x800)
        printf("%c%c", 0xC0 | (int)(character >> 6), 0x80 | (int)(character & 63));
    else if (character < 0x10000)
        printf("%c%c%c", 0xE0 | (int)(character >> 12),
               0x80 | (int)(character >> 6 & 63), 0x80 | (int)(character & 63));
    else
        printf("%c%c%c%c", 0xF0 | (int)(character >> 18),
               0x80 | (int)(character >> 12 & 63),
               0x80 | (int)(character >> 6 & 63), 0x80 | (int)(character & 63));
}

static void print_char(uint32_t character) {
    putchar('\'');
    print_character(character, '\'');
    putchar('\'');
}

static void print_string(RoupString string) {
    putchar('"');
    for (size_t index = 0; index < string.length; ++index) {
        const unsigned char byte = (unsigned char)string.data[index];
        if (byte < 128)
            print_character(byte, '"');
        else
            putchar(byte);
    }
    putchar('"');
}

static void print_uint128(RoupUint128 value) {
    char digits[40];
    char *digit = digits + sizeof digits - 1;
    *digit = '\0';
    do {
        /* Divide by 10 in steps of 32 bits. */
        const uint64_t parts[] = {value.high >> 32, value.high & UINT32_MAX,
                                  value.low >> 32, value.low & UINT32_MAX};
        uint64_t results[4];
        uint64_t rest = 0;
        for (int part = 0; part < 4; ++part) {
            const uint64_t dividend = rest << 32 | parts[part];
            results[part] = dividend / 10;
            rest = dividend % 10;
        }
        value.high = results[0] << 32 | results[1];
        value.low = results[2] << 32 | results[3];
        *--digit = (char)('0' + rest);
    } while (value.high != 0 || value.low != 0);
    fputs(digit, stdout);
}
"##;

const END: &str = r#"
/* Each line of the input has the dialect, the numbers of the language and of
 * the form, and a directive. The output for errors gets the variants that no
 * tree has. */
int main(void) {
    static char line[1 << 16];
    while (fgets(line, sizeof line, stdin) != NULL) {
        char *text;
        const unsigned long host = strtoul(line + 1, &text, 10);
        const unsigned long form = strtoul(text, &text, 10);
        ++text;
        const size_t length = strlen(text) - 1;
        const RoupParseResult *result =
            line[0] == 'm'
                ? roup_parse_openmp(text, length, (RoupHostStandard)host,
                                    (RoupSourceForm)form, NULL)
                : roup_parse_openacc(text, length, (RoupHostStandard)host,
                                     (RoupSourceForm)form, NULL);
        print_ParseResult(result);
        putchar('\n');
        roup_free(result);
    }
    for (size_t index = 0; index < sizeof variants / sizeof *variants; ++index)
        if (!has_printed[index])
            fprintf(stderr, "%s\n", variants[index]);
    return 0;
}
"#;

pub fn printer(definitions: &[Definition]) -> String {
    let mut text = String::new();
    let mut variant_names = Vec::new();
    for Definition {
        name,
        size,
        alignment,
        ..
    } in definitions
    {
        let _ = write!(
            text,
            "\nstatic_assert(sizeof(Roup{name}) == {size}, \"size of {name}\");
static_assert(alignof(Roup{name}) == {alignment}, \"alignment of {name}\");
static void print_{name}(const Roup{name} *value);"
        );
    }
    text.push('\n');
    for definition in definitions {
        let name = definition.name;
        let _ = write!(
            text,
            "\nstatic void print_{name}(const Roup{name} *value) {{\n"
        );
        match &definition.content {
            Content::Struct(fields) => {
                text_of(&mut text, &format!("{name} {{ "));
                named_fields(&mut text, fields, "value->");
            }
            Content::Enum(variants) => {
                let tag = if has_data(variants) {
                    "value->tag"
                } else {
                    "*value"
                };
                let _ = writeln!(text, "switch ({tag}) {{");
                for variant in variants {
                    let _ = writeln!(
                        text,
                        "case {}:\nhas_printed[{}] = true;",
                        constant(name, variant.name),
                        variant_names.len()
                    );
                    variant_names.push(format!("\"{name}::{}\"", variant.name));
                    let member = format!("value->{}", member(variant.name));
                    text_of(&mut text, variant.name);
                    match variant.fields.as_slice() {
                        [] => {}
                        [field] if field.name == "0" => {
                            text_of(&mut text, "(");
                            print(&mut text, &field.c_type, &member, 0);
                            text_of(&mut text, ")");
                        }
                        [field] => {
                            text_of(&mut text, &format!(" {{ {}: ", field.name));
                            print(&mut text, &field.c_type, &member, 0);
                            text_of(&mut text, " }");
                        }
                        fields => {
                            text_of(&mut text, " { ");
                            named_fields(&mut text, fields, &format!("{member}."));
                        }
                    }
                    text.push_str("return;\n");
                }
                let _ = writeln!(
                    text,
                    "}}\nfprintf(stderr, \"wrong value of {name}\\n\");\nexit(1);"
                );
            }
        }
        text.push_str("}\n");
    }
    format!(
        "{START}
static const char *const variants[] = {{{}}};
static bool has_printed[{}];
{text}{END}",
        variant_names.join(",\n"),
        variant_names.len()
    )
}

fn text_of(text: &mut String, output: &str) {
    let _ = writeln!(text, "fputs(\"{output}\", stdout);");
}

fn named_fields(text: &mut String, fields: &[Field], base: &str) {
    for (index, field) in fields.iter().enumerate() {
        let comma = if index == 0 { "" } else { ", " };
        text_of(text, &format!("{comma}{}: ", field.name));
        print(
            text,
            &field.c_type,
            &format!("{base}{}", member(field.name)),
            0,
        );
    }
    text_of(text, " }");
}

/// Prints a value. The depth makes the names of variables unique.
fn print(text: &mut String, c_type: &CType, value: &str, depth: usize) {
    let variable = format!("v{depth}");
    let _ = match c_type {
        CType::Bool => writeln!(text, "fputs({value} ? \"true\" : \"false\", stdout);"),
        CType::Char32 => writeln!(text, "print_char({value});"),
        CType::Uint32 | CType::Uint64 | CType::Size => {
            writeln!(text, "printf(\"%llu\", (unsigned long long){value});")
        }
        CType::Uint128 => writeln!(text, "print_uint128({value});"),
        CType::String => writeln!(text, "print_string({value});"),
        CType::Defined(name) => writeln!(text, "print_{name}(&{value});"),
        CType::Pointer(target) => {
            print(text, target, &format!("(*{value})"), depth);
            Ok(())
        }
        CType::Optional(target) => {
            let _ = writeln!(text, "if ({value} == NULL) {{");
            text_of(text, "None");
            text.push_str("} else {\n");
            text_of(text, "Some(");
            print(text, target, &format!("(*{value})"), depth);
            text_of(text, ")");
            writeln!(text, "}}")
        }
        CType::List(item) => {
            text_of(text, "[");
            let _ = writeln!(
                text,
                "for (size_t i{depth} = 0; i{depth} < {value}.count; ++i{depth}) {{
if (i{depth} != 0) fputs(\", \", stdout);
const {} = &{value}.items[i{depth}];",
                declaration(item, &format!("*{variable}"))
            );
            print(text, item, &format!("(*{variable})"), depth + 1);
            text.push_str("}\n");
            text_of(text, "]");
            Ok(())
        }
        CType::Wrapper {
            name,
            field,
            content,
        } => {
            let (start, end) = if *field == "0" {
                (format!("{name}("), ")")
            } else {
                (format!("{name} {{ {field}: "), " }")
            };
            text_of(text, &start);
            print(text, content, value, depth);
            text_of(text, end);
            Ok(())
        }
    };
    debug_assert!(!type_name(c_type).is_empty());
}
