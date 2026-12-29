//! `#[derive(CLayout)]` for the types of `roup` and `roup-capi`.
//!
//! The macro makes a second type with the memory layout of C, the conversion
//! to it, and the description from which the C header is generated:
//!
//! - A struct becomes a struct with the same fields, except those with
//!   `#[c_layout(skip)]`. If one field is left, the struct is that field.
//! - An enum without data becomes an enum.
//! - An enum with data becomes a tag and a union.
//!
//! It reads only what these types use: no generic parameters, and
//! variants with fields in parentheses have one field.

#![forbid(unsafe_code)]

use std::fmt::Write;
use std::iter::Peekable;

use proc_macro::{Delimiter, TokenStream, TokenTree, token_stream};

/// Makes the type with the memory layout of C.
#[proc_macro_derive(CLayout, attributes(c_layout))]
pub fn derive_c_layout(input: TokenStream) -> TokenStream {
    let item = Item::read(input);
    let code = match &item.content {
        Content::Struct(fields) => match fields.as_slice() {
            [field] => wrapper(&item, field),
            fields => structure(&item, fields),
        },
        Content::Enum(variants) => enumeration(&item, variants),
    };
    code.parse().expect("the macro writes correct Rust")
}

struct Item {
    /// The string literals of the documentation
    documentation: Vec<String>,
    name: String,
    content: Content,
}

enum Content {
    /// The fields that C sees
    Struct(Vec<Field>),
    Enum(Vec<Variant>),
}

struct Field {
    documentation: Vec<String>,
    /// The name, or the number of a field in parentheses
    name: String,
    type_name: String,
}

struct Variant {
    documentation: Vec<String>,
    name: String,
    fields: Vec<Field>,
    has_parentheses: bool,
}

/// What stands before a name
struct Attributes {
    documentation: Vec<String>,
    skip: bool,
}

type Tokens = Peekable<token_stream::IntoIter>;

impl Item {
    fn read(input: TokenStream) -> Self {
        let mut tokens = input.into_iter().peekable();
        let documentation = Attributes::read(&mut tokens).documentation;
        let keyword = word(&mut tokens);
        let name = word(&mut tokens);
        let Some(TokenTree::Group(body)) = tokens.next() else {
            panic!("`{name}` must have fields or variants and no generic parameters");
        };
        let content = match keyword.as_str() {
            "struct" => Content::Struct(Field::read_all(body.stream(), body.delimiter())),
            "enum" => Content::Enum(
                parts(body.stream())
                    .into_iter()
                    .map(|part| Variant::read(&mut part.into_iter().peekable()))
                    .collect(),
            ),
            _ => panic!("`{name}` is neither a struct nor an enum"),
        };
        Self {
            documentation,
            name,
            content,
        }
    }
}

impl Attributes {
    /// Reads the attributes and the visibility
    fn read(tokens: &mut Tokens) -> Self {
        let mut attributes = Self {
            documentation: Vec::new(),
            skip: false,
        };
        while tokens
            .next_if(|token| matches!(token, TokenTree::Punct(mark) if mark.as_char() == '#'))
            .is_some()
        {
            let Some(TokenTree::Group(group)) = tokens.next() else {
                panic!("an attribute stands in brackets");
            };
            let mut content = group.stream().into_iter().peekable();
            match word(&mut content).as_str() {
                "doc" => {
                    if let Some(TokenTree::Literal(text)) = content.nth(1) {
                        attributes.documentation.push(text.to_string());
                    }
                }
                "c_layout" => match content.next() {
                    Some(TokenTree::Group(options)) if options.to_string() == "(skip)" => {
                        attributes.skip = true;
                    }
                    _ => panic!("the only option of `c_layout` is `skip`"),
                },
                _ => {}
            }
        }
        let is_public = |token: &TokenTree| matches!(token, TokenTree::Ident(word) if word.to_string() == "pub");
        if tokens.next_if(is_public).is_some() {
            tokens.next_if(|token| matches!(token, TokenTree::Group(_)));
        }
        attributes
    }
}

impl Field {
    /// Reads the fields in braces or parentheses that C sees
    fn read_all(body: TokenStream, delimiter: Delimiter) -> Vec<Self> {
        let mut fields = Vec::new();
        for (index, part) in parts(body).into_iter().enumerate() {
            let mut tokens = part.into_iter().peekable();
            let attributes = Attributes::read(&mut tokens);
            let name = if delimiter == Delimiter::Brace {
                let name = word(&mut tokens);
                tokens.next();
                name
            } else {
                index.to_string()
            };
            if !attributes.skip {
                fields.push(Self {
                    documentation: attributes.documentation,
                    name,
                    type_name: tokens.collect::<TokenStream>().to_string(),
                });
            }
        }
        fields
    }
}

impl Variant {
    fn read(tokens: &mut Tokens) -> Self {
        let documentation = Attributes::read(tokens).documentation;
        let name = word(tokens);
        let (fields, has_parentheses) = match tokens.next() {
            Some(TokenTree::Group(body)) => (
                Field::read_all(body.stream(), body.delimiter()),
                body.delimiter() == Delimiter::Parenthesis,
            ),
            // The number of a variant doesn't matter.
            _ => (Vec::new(), false),
        };
        assert!(
            !has_parentheses || fields.len() == 1,
            "`{name}` needs names for its fields"
        );
        Self {
            documentation,
            name,
            fields,
            has_parentheses,
        }
    }

    /// Writes a pattern or an expression with the fields.
    fn with_fields(&self, path: &str, field: impl Fn(&Field) -> String) -> String {
        let name = &self.name;
        let fields: Vec<_> = self.fields.iter().map(field).collect();
        match (fields.is_empty(), self.has_parentheses) {
            (true, _) => format!("{path}::{name}"),
            (false, true) => format!("{path}::{name}({})", fields.join(", ")),
            (false, false) => format!("{path}::{name} {{ {} }}", fields.join(", ")),
        }
    }
}

/// Reads a name.
fn word(tokens: &mut Tokens) -> String {
    match tokens.next() {
        Some(TokenTree::Ident(word)) => word.to_string(),
        other => panic!("expected a name instead of {other:?}"),
    }
}

/// Splits fields or variants at the commas that are not between `<` and `>`.
fn parts(body: TokenStream) -> Vec<TokenStream> {
    let mut parts = Vec::new();
    let mut part = Vec::new();
    let mut depth = 0_usize;
    for token in body {
        if let TokenTree::Punct(mark) = &token {
            match mark.as_char() {
                '<' => depth += 1,
                '>' => depth -= 1,
                ',' if depth == 0 => {
                    parts.push(part.drain(..).collect());
                    continue;
                }
                _ => {}
            }
        }
        part.push(token);
    }
    if !part.is_empty() {
        parts.push(part.into_iter().collect());
    }
    parts
}

/// A type with a single field: C sees only the field.
fn wrapper(item: &Item, field: &Field) -> String {
    let name = &item.name;
    let field_name = &field.name;
    let field_type = &field.type_name;
    format!(
        "#[automatically_derived]
         impl ::roup::c_layout::CLayout for {name} {{
             type C = <{field_type} as ::roup::c_layout::CLayout>::C;
             type Target = <{field_type} as ::roup::c_layout::CLayout>::Target;
             fn to_c(&self, memory: &mut ::roup::c_layout::Memory) -> Self::C {{
                 ::roup::c_layout::CLayout::to_c(&self.{field_name}, memory)
             }}
             fn place(&self, memory: &mut ::roup::c_layout::Memory) -> *const Self::Target {{
                 ::roup::c_layout::CLayout::place(&self.{field_name}, memory)
             }}
             fn c_type() -> ::roup::c_layout::CType {{
                 ::roup::c_layout::CType::Wrapper {{
                     name: {name:?},
                     field: {field_name:?},
                     content: Box::new(<{field_type} as ::roup::c_layout::CLayout>::c_type()),
                 }}
             }}
             fn define(definitions: &mut ::roup::c_layout::Definitions) {{
                 <{field_type} as ::roup::c_layout::CLayout>::define(definitions);
             }}
         }}"
    )
}

fn structure(item: &Item, fields: &[Field]) -> String {
    let name = &item.name;
    let mut members = String::new();
    let mut values = String::new();
    for Field {
        name, type_name, ..
    } in fields
    {
        let _ = write!(
            members,
            "pub {name}: <{type_name} as ::roup::c_layout::CLayout>::C, "
        );
        let _ = write!(
            values,
            "{name}: ::roup::c_layout::CLayout::to_c(&self.{name}, memory), "
        );
    }
    implementation(
        item,
        &format!("pub struct C {{ {members} }}"),
        &format!("C {{ {values} }}"),
        &format!(
            "Struct(vec![{}])",
            fields.iter().map(describe_field).collect::<String>()
        ),
        name,
    )
}

fn enumeration(item: &Item, variants: &[Variant]) -> String {
    let name = &item.name;
    let mut members = String::new();
    let mut arms = String::new();
    let mut descriptions = String::new();
    for variant in variants {
        let member = variant.with_fields("C", |field| {
            let layout = format!("<{} as ::roup::c_layout::CLayout>::C", field.type_name);
            if variant.has_parentheses {
                layout
            } else {
                format!("{}: {layout}", field.name)
            }
        });
        let _ = write!(members, "{}, ", member.trim_start_matches("C::"));
        let binding = |field: &Field| {
            if variant.has_parentheses {
                "content".to_owned()
            } else {
                field.name.clone()
            }
        };
        let pattern = variant.with_fields("Self", binding);
        let value = variant.with_fields("C", |field| {
            let binding = binding(field);
            let value = format!("::roup::c_layout::CLayout::to_c({binding}, memory)");
            if variant.has_parentheses {
                value
            } else {
                format!("{binding}: {value}")
            }
        });
        let _ = write!(arms, "{pattern} => {value}, ");
        let _ = write!(
            descriptions,
            "::roup::c_layout::Variant {{ name: {:?}, documentation: &[{}], fields: vec![{}] }}, ",
            variant.name,
            variant.documentation.join(", "),
            variant
                .fields
                .iter()
                .map(describe_field)
                .collect::<String>()
        );
    }
    let mut code = implementation(
        item,
        &format!("pub enum C {{ {members} }}"),
        &format!("match self {{ {arms} }}"),
        &format!("Enum(vec![{descriptions}])"),
        name,
    );
    if variants.iter().all(|variant| variant.fields.is_empty()) {
        let values: String = variants
            .iter()
            .map(|variant| format!("Self::{}, ", variant.name))
            .collect();
        let _ = write!(
            code,
            "#[automatically_derived]
             impl ::roup::c_layout::CEnum for {name} {{
                 const VALUES: &'static [Self] = &[{values}];
             }}"
        );
    }
    code
}

fn describe_field(field: &Field) -> String {
    format!(
        "definitions.field::<{}>({:?}, &[{}]), ",
        field.type_name,
        field.name,
        field.documentation.join(", ")
    )
}

fn implementation(item: &Item, c_type: &str, value: &str, description: &str, name: &str) -> String {
    let documentation = item.documentation.join(", ");
    format!(
        "#[allow(dead_code, unused_variables)]
         const _: () = {{
             #[derive(Clone, Copy)]
             #[repr(C)]
             {c_type}

             #[automatically_derived]
             impl ::roup::c_layout::CLayout for {name} {{
                 type C = C;
                 type Target = C;
                 fn to_c(&self, memory: &mut ::roup::c_layout::Memory) -> C {{
                     {value}
                 }}
                 fn place(&self, memory: &mut ::roup::c_layout::Memory) -> *const C {{
                     let value = self.to_c(memory);
                     memory.place(value)
                 }}
                 fn c_type() -> ::roup::c_layout::CType {{
                     ::roup::c_layout::CType::Defined({name:?})
                 }}
                 fn define(definitions: &mut ::roup::c_layout::Definitions) {{
                     definitions.define::<C>({name:?}, &[{documentation}], |definitions| {{
                         ::roup::c_layout::Content::{description}
                     }});
                 }}
             }}
         }};"
    )
}
