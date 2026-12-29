//! Parser-boundary semantic payload parsers.
//!
//! This module is the only runtime boundary that may interpret directive and
//! clause payload text as OpenMP/OpenACC keywords. IR conversion code consumes
//! the typed results from here instead of branching on raw strings.

use std::{borrow::Cow, collections::HashSet};

use crate::ast::{
    OmpClauseKind, OmpClauseSourceAlias, OmpDirective, OmpDirectiveKind, OmpSelector,
    OmpSelectorConstruct, OmpSelectorDeviceTrait, OmpSelectorEntry, OmpSelectorExtensionProperty,
    OmpSelectorExtensionTrait, OmpSelectorImplementationTrait, OmpSelectorImplementationTraitKind,
    OmpSelectorNameListKind, OmpSelectorNameListTrait, OmpSelectorRequirement,
    OmpSelectorTraitValue,
};
use crate::host::{BinaryOp, ExprKind, HostLanguage};
use crate::ir::{
    ClauseData, ClauseItem, ConversionError, Expression, Identifier, MemoryOrder, OmpApplyLoopKind,
    OmpApplyLoopModifier, ParserConfig, RequireModifier, lang,
};
use crate::lexer::{Language as LexerLanguage, LogicalSource};
use crate::parser::clause::{lookup_clause_name, parse_variable_list};
use crate::parser::omp_clause::{
    ClauseArgument, holds_directives, parse_clause_argument, split_construct,
};
use crate::parser::{Clause, ClauseKind, ClauseName};

/// Return a canonical payload keyword only for a case-insensitive host
/// language. C and C++ payload spelling is retained verbatim so a case variant
/// of a standardized keyword cannot be mistaken for that keyword.
fn payload_keyword<'a>(value: &'a str, config: &ParserConfig) -> Cow<'a, str> {
    if matches!(config.host_language(), HostLanguage::Fortran) {
        Cow::Owned(value.to_ascii_lowercase())
    } else {
        Cow::Borrowed(value)
    }
}

fn payload_keyword_eq(value: &str, expected: &str, config: &ParserConfig) -> bool {
    if matches!(config.host_language(), HostLanguage::Fortran) {
        value.eq_ignore_ascii_case(expected)
    } else {
        value == expected
    }
}

fn skip_host_trivia<'a>(input: &'a str, config: &ParserConfig) -> Result<&'a str, ConversionError> {
    let result = if matches!(config.host_language(), HostLanguage::Fortran) {
        crate::lexer::skip_fortran_space_and_comments(input)
    } else {
        crate::lexer::skip_space_and_comments(input)
    };
    result.map(|(rest, _)| rest).map_err(|error| {
        ConversionError::InvalidClauseSyntax(format!("invalid host-language trivia: {error:?}"))
    })
}

pub(crate) fn parse_acc_identifier_list(
    content: &str,
    config: &ParserConfig,
) -> Result<Vec<ClauseItem>, ConversionError> {
    lang::parse_clause_item_list(content, config)?
        .into_iter()
        .map(|item| match item {
            ClauseItem::Identifier(_)
            | ClauseItem::Variable(_)
            | ClauseItem::FortranCommonBlock(_) => Ok(item),
            ClauseItem::Expression(expression) => Err(ConversionError::InvalidClauseSyntax(
                format!("variable or locator list contains a general expression: `{expression}`"),
            )),
        })
        .collect()
}

/// Parse exactly one clause assignment-expression.
///
/// Top-level commas delimit OpenMP/OpenACC arguments. A comma operator in a
/// single-expression slot therefore needs its own parentheses; calls and
/// explicitly parenthesized comma expressions remain single entries.
pub(crate) fn parse_single_clause_expression(
    source: &str,
    config: &ParserConfig,
    subject: &str,
) -> Result<Expression, ConversionError> {
    let expression = Expression::new(source.trim(), config)?;
    if matches!(
        expression.ast().kind,
        ExprKind::Binary {
            op: BinaryOp::Comma,
            ..
        }
    ) {
        return Err(ConversionError::InvalidClauseSyntax(format!(
            "{subject} requires exactly one assignment-expression"
        )));
    }
    Ok(expression)
}

pub(crate) fn parse_apply_clause(
    content: &str,
    config: &ParserConfig,
    source: &LogicalSource<'_>,
) -> Result<(Option<OmpApplyLoopModifier>, Vec<OmpDirective>), ConversionError> {
    let content = content.trim();
    if content.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(
            "apply clause requires at least one applied directive".to_string(),
        ));
    }

    let (loop_modifier, directives_source) = if let Some((modifier_source, directives_source)) =
        lang::split_once_top_level(content, ':')?
    {
        let modifier_source = modifier_source.trim();
        let directives_source = directives_source.trim();
        if modifier_source.is_empty() || directives_source.is_empty() {
            return Err(ConversionError::InvalidClauseSyntax(
                "apply loop modifier and applied-directive list must not be empty".to_string(),
            ));
        }
        (
            Some(parse_apply_loop_modifier(modifier_source, config)?),
            directives_source,
        )
    } else {
        (None, content)
    };

    let applied_directives = split_top_level_items(directives_source)?
        .into_iter()
        .map(str::trim)
        .map(|directive_source| {
            parse_nested_directive(directive_source, config, source)?.ok_or_else(|| {
                ConversionError::InvalidClauseSyntax(
                    "apply clause requires an OpenMP directive specification".to_string(),
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    if applied_directives.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(
            "apply clause requires at least one applied directive".to_string(),
        ));
    }
    Ok((loop_modifier, applied_directives))
}

fn parse_apply_loop_modifier(
    source: &str,
    config: &ParserConfig,
) -> Result<OmpApplyLoopModifier, ConversionError> {
    let source = source.trim();
    let (keyword_source, indices_source) = if let Some(open) = source.find('(') {
        let indices = extract_paren_arg(source)?.ok_or_else(|| {
            ConversionError::InvalidClauseSyntax(
                "apply loop modifier must contain one complete indices list".to_string(),
            )
        })?;
        if indices.trim().is_empty() {
            return Err(ConversionError::InvalidClauseSyntax(
                "apply loop modifier indices must not be empty".to_string(),
            ));
        }
        (source[..open].trim(), Some(indices))
    } else {
        (source, None)
    };

    let kind = match payload_keyword(keyword_source, config).as_ref() {
        "fused" => OmpApplyLoopKind::Fused,
        "grid" => OmpApplyLoopKind::Grid,
        "identity" => OmpApplyLoopKind::Identity,
        "interchanged" => OmpApplyLoopKind::Interchanged,
        "intratile" => OmpApplyLoopKind::Intratile,
        "offsets" => OmpApplyLoopKind::Offsets,
        "reversed" => OmpApplyLoopKind::Reversed,
        "split" => OmpApplyLoopKind::Split,
        "unrolled" => OmpApplyLoopKind::Unrolled,
        _ => {
            return Err(ConversionError::InvalidClauseSyntax(format!(
                "unknown apply loop modifier: {keyword_source}"
            )));
        }
    };
    let indices = indices_source
        .map(split_top_level_items)
        .transpose()?
        .unwrap_or_default()
        .into_iter()
        .map(str::trim)
        .map(|index| Expression::new(index, config).map_err(ConversionError::from))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(OmpApplyLoopModifier { kind, indices })
}

pub(crate) fn parse_metadirective_selector(
    clause: &Clause<'_>,
    config: &ParserConfig,
    source: &LogicalSource<'_>,
) -> Result<ClauseData, ConversionError> {
    if let ClauseKind::Parenthesized(ref content) = clause.kind {
        let raw = content.as_ref();
        let mode = match lookup_clause_name(clause.name.as_ref()) {
            ClauseName::When => SelectorClauseMode::When,
            ClauseName::Match => SelectorClauseMode::Match,
            ClauseName::Otherwise => SelectorClauseMode::Otherwise,
            other => {
                return Err(ConversionError::InvalidClauseSyntax(format!(
                    "{other:?} is not a metadirective selector clause"
                )));
            }
        };
        let kind = match mode {
            SelectorClauseMode::When => OmpClauseKind::When,
            SelectorClauseMode::Match => OmpClauseKind::Match,
            SelectorClauseMode::Otherwise => OmpClauseKind::Otherwise,
        };
        let selector = parse_selector_content(raw, config, mode, source)?;
        Ok(ClauseData::MetadirectiveSelector {
            kind,
            selector: Box::new(selector),
        })
    } else {
        Err(ConversionError::InvalidClauseSyntax(
            "metadirective selector requires parentheses".to_string(),
        ))
    }
}

#[derive(Clone, Copy)]
enum SelectorClauseMode {
    When,
    Match,
    Otherwise,
}

fn parse_selector_content(
    content: &str,
    config: &ParserConfig,
    mode: SelectorClauseMode,
    source: &LogicalSource<'_>,
) -> Result<OmpSelector, ConversionError> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(
            "metadirective selector content must not be empty".to_string(),
        ));
    }

    if matches!(mode, SelectorClauseMode::Otherwise) {
        let directive = parse_nested_directive(trimmed, config, source)?.ok_or_else(|| {
            ConversionError::InvalidClauseSyntax(
                "otherwise clause requires a nested directive".to_string(),
            )
        })?;
        return OmpSelector::new(Vec::new(), Some(Box::new(directive)))
            .map_err(|error| ConversionError::InvalidClauseSyntax(error.to_string()));
    }

    let (selector_part, nested_directive_part) = split_selector_and_directive(trimmed)?;
    match mode {
        SelectorClauseMode::When
            if nested_directive_part.is_none_or(|directive| directive.trim().is_empty()) =>
        {
            return Err(ConversionError::InvalidClauseSyntax(
                "when clause requires a directive variant after ':'".to_string(),
            ));
        }
        SelectorClauseMode::Match if nested_directive_part.is_some() => {
            return Err(ConversionError::InvalidClauseSyntax(
                "match clause does not accept a nested directive".to_string(),
            ));
        }
        _ => {}
    }
    if selector_part.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(
            "context selector specification must not be empty".to_string(),
        ));
    }

    let mut entries = Vec::new();
    let mut nested_directive = None;
    let mut saw_device = false;
    let mut saw_target_device = false;
    let mut saw_implementation = false;
    let mut saw_user = false;
    let mut saw_construct = false;

    // Parse selector key/value pairs (device, implementation, user, construct)
    for entry in split_top_level_items(selector_part)? {
        let entry = entry.trim();
        if entry.is_empty() {
            return Err(ConversionError::InvalidClauseSyntax(
                "context selector entries must not be empty".to_string(),
            ));
        }
        let (key, value) = lang::split_once_top_level(entry, '=')?.ok_or_else(|| {
            ConversionError::InvalidClauseSyntax(format!(
                "context selector entry requires '=': {entry}"
            ))
        })?;
        let raw_key = key.trim();
        let key_source = raw_key.trim_start();
        let key_end = key_source
            .char_indices()
            .take_while(|(_, character)| *character == '_' || character.is_alphanumeric())
            .last()
            .map_or(0, |(index, character)| index + character.len_utf8());
        if key_end == 0 {
            return Err(ConversionError::InvalidClauseSyntax(format!(
                "context selector key must be an identifier: {raw_key}"
            )));
        }
        let key_remainder = skip_host_trivia(&key_source[key_end..], config)?;
        if !key_remainder.is_empty() {
            return Err(ConversionError::InvalidClauseSyntax(format!(
                "unexpected tokens after context selector key: {raw_key}"
            )));
        }
        let key = payload_keyword(&key_source[..key_end], config);
        let value = value.trim();
        if key.is_empty() || value.is_empty() {
            return Err(ConversionError::InvalidClauseSyntax(format!(
                "context selector key and value must not be empty: {entry}"
            )));
        }
        match key.as_ref() {
            "device" => {
                if saw_device {
                    return Err(ConversionError::InvalidClauseSyntax(
                        "duplicate device selector".to_string(),
                    ));
                }
                saw_device = true;
                entries.push(OmpSelectorEntry::Device {
                    traits: parse_device_selector(value, config, false)?,
                });
            }
            "target_device" => {
                if saw_target_device {
                    return Err(ConversionError::InvalidClauseSyntax(
                        "duplicate target_device selector".to_string(),
                    ));
                }
                saw_target_device = true;
                entries.push(OmpSelectorEntry::TargetDevice {
                    traits: parse_device_selector(value, config, true)?,
                });
            }
            "implementation" => {
                if saw_implementation {
                    return Err(ConversionError::InvalidClauseSyntax(
                        "duplicate implementation selector".to_string(),
                    ));
                }
                saw_implementation = true;
                entries.push(OmpSelectorEntry::Implementation {
                    traits: parse_impl_selector(value, config)?,
                });
            }
            "user" => {
                if saw_user {
                    return Err(ConversionError::InvalidClauseSyntax(
                        "duplicate user selector".to_string(),
                    ));
                }
                saw_user = true;
                let (score, condition) = parse_user_selector(value, config)?;
                entries.push(OmpSelectorEntry::User {
                    score: score.map(Box::new),
                    condition: Box::new(condition),
                });
            }
            "construct" => {
                if saw_construct {
                    return Err(ConversionError::InvalidClauseSyntax(
                        "duplicate construct selector".to_string(),
                    ));
                }
                saw_construct = true;
                entries.push(OmpSelectorEntry::Construct {
                    constructs: parse_constructs_selector(value, config, source)?,
                });
            }
            _ => {
                return Err(ConversionError::InvalidClauseSyntax(format!(
                    "unknown metadirective selector key: {raw_key}"
                )));
            }
        }
    }

    // Nested directive after colon (parse into nested_directive AST)
    if let Some(nested) = nested_directive_part {
        let nested_trimmed = nested.trim();
        if !nested_trimmed.is_empty()
            && let Some(dir) = parse_nested_directive(nested_trimmed, config, source)?
        {
            nested_directive = Some(Box::new(dir));
        }
    }

    OmpSelector::new(entries, nested_directive)
        .map_err(|error| ConversionError::InvalidClauseSyntax(error.to_string()))
}

pub(crate) fn parse_nested_directive(
    text: &str,
    config: &ParserConfig,
    source: &LogicalSource<'_>,
) -> Result<Option<OmpDirective>, ConversionError> {
    let lexer_lang = map_host_language_to_lexer(config.host_language());
    let nested_config = config.enter_nested_structure().map_err(|message| {
        ConversionError::InvalidClauseSyntax(format!(
            "nested directive exceeds the parser limit: {message}"
        ))
    })?;
    // Use the OpenMP parser with its complete directive/clause registries so
    // combined constructs (e.g., teams distribute parallel for) parse the same
    // way as top-level directives instead of devolving into pseudo-clauses.
    let parser = crate::parser::openmp::parser().with_language(lexer_lang);
    let nested = parser
        .parse_body_ast_in_source(text, &nested_config, source)
        .map_err(|error| {
            ConversionError::InvalidClauseSyntax(format!(
                "invalid nested OpenMP directive: {error}"
            ))
        })?;

    match nested {
        crate::ast::RoupDirective::OpenMp(directive) => Ok(Some(*directive)),
        crate::ast::RoupDirective::OpenAcc(_) => Err(ConversionError::InvalidClauseSyntax(
            "OpenACC directive is not valid in a nested OpenMP directive specification".to_string(),
        )),
    }
}

fn split_selector_and_directive(input: &str) -> Result<(&str, Option<&str>), ConversionError> {
    if let Some((left, right)) = lang::split_once_top_level(input, ':')? {
        Ok((left.trim(), Some(right.trim())))
    } else {
        Ok((input, None))
    }
}

fn map_host_language_to_lexer(lang: HostLanguage) -> LexerLanguage {
    match lang {
        HostLanguage::C | HostLanguage::Cpp => LexerLanguage::C,
        HostLanguage::Fortran => LexerLanguage::FortranFree,
    }
}

fn parse_device_selector(
    value: &str,
    config: &ParserConfig,
    target_device: bool,
) -> Result<Vec<OmpSelectorDeviceTrait>, ConversionError> {
    let mut traits = Vec::new();
    let mut names = HashSet::new();
    let selector_name = if target_device {
        "target_device"
    } else {
        "device"
    };
    let inner = require_selector_braces(value, selector_name, config)?;

    for item in split_top_level_items(inner)? {
        let item = item.trim();
        if item.is_empty() {
            return Err(ConversionError::InvalidClauseSyntax(
                "device selector traits must not be empty".to_string(),
            ));
        }
        if let Some(args) = parse_selector_trait_call(item, "kind", config)? {
            insert_selector_trait_name(&mut names, "kind")?;
            let (_, name_list) =
                parse_name_list_selector_trait(args, OmpSelectorNameListKind::Kind, false, config)?;
            traits.push(OmpSelectorDeviceTrait::NameList(name_list));
        } else if let Some(args) = parse_selector_trait_call(item, "isa", config)? {
            insert_selector_trait_name(&mut names, "isa")?;
            let (_, name_list) =
                parse_name_list_selector_trait(args, OmpSelectorNameListKind::Isa, false, config)?;
            traits.push(OmpSelectorDeviceTrait::NameList(name_list));
        } else if let Some(args) = parse_selector_trait_call(item, "arch", config)? {
            insert_selector_trait_name(&mut names, "arch")?;
            let (_, name_list) =
                parse_name_list_selector_trait(args, OmpSelectorNameListKind::Arch, false, config)?;
            traits.push(OmpSelectorDeviceTrait::NameList(name_list));
        } else if let Some(expr) = parse_selector_trait_call(item, "device_num", config)? {
            insert_selector_trait_name(&mut names, "device_num")?;
            if !target_device {
                return Err(ConversionError::InvalidClauseSyntax(
                    "device_num is only valid in a target_device selector set".to_string(),
                ));
            }
            let (score, val) = parse_scored_value(expr, config)?;
            if score.is_some() {
                return Err(ConversionError::InvalidClauseSyntax(
                    "trait scores are not permitted in target_device selector traits".to_string(),
                ));
            }
            let expr_text = val.trim();
            if expr_text.is_empty() {
                return Err(ConversionError::InvalidClauseSyntax(
                    "device_num selector requires an expression".to_string(),
                ));
            }
            traits.push(OmpSelectorDeviceTrait::DeviceNum(Expression::new(
                expr_text, config,
            )?));
        } else if let Some(args) = parse_selector_trait_call(item, "uid", config)? {
            insert_selector_trait_name(&mut names, "uid")?;
            if !target_device {
                return Err(ConversionError::InvalidClauseSyntax(
                    "uid is only valid in a target_device selector set".to_string(),
                ));
            }
            let (score, value) = parse_scored_value(args, config)?;
            if score.is_some() {
                return Err(ConversionError::InvalidClauseSyntax(
                    "trait scores are not permitted in target_device selector traits".to_string(),
                ));
            }
            if split_top_level_items(value)?.len() != 1 {
                return Err(ConversionError::InvalidClauseSyntax(
                    "uid selector requires exactly one property".to_string(),
                ));
            }
            traits.push(OmpSelectorDeviceTrait::Uid(parse_selector_trait_value(
                value, config,
            )?));
        } else {
            let extension = parse_selector_extension_trait(item, config)?;
            insert_selector_trait_name(&mut names, extension.name().as_str())?;
            traits.push(OmpSelectorDeviceTrait::Extension(extension));
        }
    }

    if traits.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(
            "device selector requires at least one trait".to_string(),
        ));
    }
    Ok(traits)
}

fn parse_impl_selector(
    value: &str,
    config: &ParserConfig,
) -> Result<Vec<OmpSelectorImplementationTrait>, ConversionError> {
    let mut traits = Vec::new();
    let mut names = HashSet::new();
    let inner = require_selector_braces(value, "implementation", config)?;

    for item in split_top_level_items(inner)? {
        let item = item.trim();
        if item.is_empty() {
            return Err(ConversionError::InvalidClauseSyntax(
                "implementation selector traits must not be empty".to_string(),
            ));
        }
        if let Some(args) = parse_selector_trait_call(item, "vendor", config)? {
            insert_selector_trait_name(&mut names, "vendor")?;
            let (score, name_list) = parse_name_list_selector_trait(
                args,
                OmpSelectorNameListKind::Vendor,
                true,
                config,
            )?;
            traits.push(OmpSelectorImplementationTrait::new(
                score,
                OmpSelectorImplementationTraitKind::NameList(name_list),
            ));
        } else if let Some(args) = parse_selector_trait_call(item, "extension", config)? {
            insert_selector_trait_name(&mut names, "extension")?;
            let (score, name_list) = parse_name_list_selector_trait(
                args,
                OmpSelectorNameListKind::Extension,
                true,
                config,
            )?;
            traits.push(OmpSelectorImplementationTrait::new(
                score,
                OmpSelectorImplementationTraitKind::NameList(name_list),
            ));
        } else if let Some(args) =
            parse_selector_trait_call(item, "atomic_default_mem_order", config)?
        {
            insert_selector_trait_name(&mut names, "atomic_default_mem_order")?;
            let (score, order) = parse_scored_value(args, config)?;
            if split_top_level_items(order)?.len() != 1 {
                return Err(ConversionError::InvalidClauseSyntax(
                    "atomic_default_mem_order requires exactly one memory order".to_string(),
                ));
            }
            traits.push(OmpSelectorImplementationTrait::new(
                score,
                OmpSelectorImplementationTraitKind::AtomicDefaultMemOrder(parse_memory_order(
                    order, config,
                )?),
            ));
        } else if let Some(args) = parse_selector_trait_call(item, "requires", config)? {
            insert_selector_trait_name(&mut names, "requires")?;
            let (score, properties) = parse_scored_value(args, config)?;
            let requirements = split_top_level_items(properties)?
                .into_iter()
                .map(|property| parse_selector_requirement(property.trim(), config))
                .collect::<Result<Vec<_>, _>>()?;
            if requirements.is_empty() {
                return Err(ConversionError::InvalidClauseSyntax(
                    "requires selector needs at least one clause property".to_string(),
                ));
            }
            traits.push(OmpSelectorImplementationTrait::new(
                score,
                OmpSelectorImplementationTraitKind::Requires(requirements),
            ));
        } else {
            let (name, argument) = parse_selector_named_form(item, config)?;
            insert_selector_trait_name(&mut names, name.as_str())?;
            let normalized = payload_keyword(name.as_str(), config);
            let kind = if let Some(requirement) =
                parse_legacy_selector_requirement(normalized.as_ref(), argument, config)?
            {
                OmpSelectorImplementationTraitKind::Requirement(requirement)
            } else {
                let (score, properties) = match argument {
                    Some(argument) => {
                        let (score, properties) = parse_scored_value(argument, config)?;
                        (score, Some(properties))
                    }
                    None => (None, None),
                };
                traits.push(OmpSelectorImplementationTrait::new(
                    score,
                    OmpSelectorImplementationTraitKind::Extension(
                        parse_selector_extension_trait_from_parts(name, properties, config)?,
                    ),
                ));
                continue;
            };
            traits.push(OmpSelectorImplementationTrait::new(None, kind));
        }
    }

    if traits.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(
            "implementation selector requires at least one trait".to_string(),
        ));
    }
    Ok(traits)
}

fn insert_selector_trait_name(
    names: &mut HashSet<String>,
    name: &str,
) -> Result<(), ConversionError> {
    if names.insert(name.to_string()) {
        Ok(())
    } else {
        Err(ConversionError::InvalidClauseSyntax(format!(
            "duplicate {name} selector trait"
        )))
    }
}

fn parse_name_list_selector_trait(
    arguments: &str,
    kind: OmpSelectorNameListKind,
    allow_score: bool,
    config: &ParserConfig,
) -> Result<(Option<Expression>, OmpSelectorNameListTrait), ConversionError> {
    let (score, property_source) = parse_scored_value(arguments, config)?;
    if score.is_some() && !allow_score {
        return Err(ConversionError::InvalidClauseSyntax(
            "trait scores are permitted only in the implementation selector set".to_string(),
        ));
    }
    let properties = split_top_level_items(property_source)?
        .into_iter()
        .map(|property| parse_selector_trait_value(property.trim(), config))
        .collect::<Result<Vec<_>, _>>()?;
    let name_list = OmpSelectorNameListTrait::new(kind, properties)
        .map_err(|error| ConversionError::InvalidClauseSyntax(error.to_string()))?;
    Ok((score, name_list))
}

fn parse_selector_requirement(
    source: &str,
    config: &ParserConfig,
) -> Result<OmpSelectorRequirement, ConversionError> {
    let (name, argument) = parse_selector_named_form(source, config)?;
    let normalized = payload_keyword(name.as_str(), config);
    let requirement = match normalized.as_ref() {
        "atomic_default_mem_order" => {
            let order = argument.ok_or_else(|| {
                ConversionError::InvalidClauseSyntax(
                    "atomic_default_mem_order requires one memory-order property".to_string(),
                )
            })?;
            return Ok(OmpSelectorRequirement::new(
                RequireModifier::AtomicDefaultMemOrder(parse_memory_order(order, config)?),
                None,
            ));
        }
        "reverse_offload" => RequireModifier::ReverseOffload,
        "unified_address" => RequireModifier::UnifiedAddress,
        "unified_shared_memory" => RequireModifier::UnifiedSharedMemory,
        "dynamic_allocators" => RequireModifier::DynamicAllocators,
        "self_maps" => RequireModifier::SelfMaps,
        "device_safesync" => RequireModifier::DeviceSafesync,
        name if name.starts_with("ext_") => RequireModifier::ExtImplementationDefinedRequirement(
            Some(name_from_selector(name, config)?),
        ),
        _ => {
            return Err(ConversionError::InvalidClauseSyntax(format!(
                "unknown requires selector clause property: {source}"
            )));
        }
    };
    let required = argument
        .map(str::trim)
        .filter(|argument| !argument.is_empty())
        .map(|argument| Expression::new(argument, config))
        .transpose()?;
    Ok(OmpSelectorRequirement::new(requirement, required))
}

fn parse_legacy_selector_requirement(
    name: &str,
    argument: Option<&str>,
    config: &ParserConfig,
) -> Result<Option<RequireModifier>, ConversionError> {
    let requirement = match name {
        "reverse_offload" => Some(RequireModifier::ReverseOffload),
        "unified_address" => Some(RequireModifier::UnifiedAddress),
        "unified_shared_memory" => Some(RequireModifier::UnifiedSharedMemory),
        "dynamic_allocators" => Some(RequireModifier::DynamicAllocators),
        "self_maps" => Some(RequireModifier::SelfMaps),
        "device_safesync" => Some(RequireModifier::DeviceSafesync),
        _ => None,
    };
    if requirement.is_some() && argument.is_some() {
        return Err(ConversionError::InvalidClauseSyntax(format!(
            "legacy implementation trait {name} is a non-property trait"
        )));
    }
    let _ = config;
    Ok(requirement)
}

fn name_from_selector(name: &str, config: &ParserConfig) -> Result<Identifier, ConversionError> {
    Identifier::new(payload_keyword(name, config).as_ref()).map_err(Into::into)
}

fn parse_selector_extension_trait(
    source: &str,
    config: &ParserConfig,
) -> Result<OmpSelectorExtensionTrait, ConversionError> {
    let (name, argument) = parse_selector_named_form(source, config)?;
    parse_selector_extension_trait_from_parts(name, argument, config)
}

fn parse_selector_extension_trait_from_parts(
    name: Identifier,
    argument: Option<&str>,
    config: &ParserConfig,
) -> Result<OmpSelectorExtensionTrait, ConversionError> {
    let properties = argument
        .map(split_top_level_items)
        .transpose()?
        .unwrap_or_default()
        .into_iter()
        .map(|property| parse_selector_extension_property(property.trim(), config))
        .collect::<Result<Vec<_>, _>>()?;
    OmpSelectorExtensionTrait::new(name, properties)
        .map_err(|error| ConversionError::InvalidClauseSyntax(error.to_string()))
}

fn parse_selector_extension_property(
    source: &str,
    config: &ParserConfig,
) -> Result<OmpSelectorExtensionProperty, ConversionError> {
    if let Ok(value) = parse_selector_trait_value(source, config) {
        return Ok(OmpSelectorExtensionProperty::Name(value));
    }
    if let Some((name, argument)) = parse_selector_extension_property_call(source, config)? {
        let nested_config = config.enter_nested_structure().map_err(|message| {
            ConversionError::InvalidClauseSyntax(format!(
                "nested selector extension property exceeds the parser limit: {message}"
            ))
        })?;
        let properties = split_top_level_items(argument)?
            .into_iter()
            .map(|property| parse_selector_extension_property(property.trim(), &nested_config))
            .collect::<Result<Vec<_>, _>>()?;
        if properties.is_empty() {
            return Err(ConversionError::InvalidClauseSyntax(
                "extension property calls require at least one property".to_string(),
            ));
        }
        return Ok(OmpSelectorExtensionProperty::Call { name, properties });
    }
    Ok(OmpSelectorExtensionProperty::ConstantInteger(
        Expression::new(source, config)?,
    ))
}

fn parse_selector_extension_property_call<'a>(
    source: &'a str,
    config: &ParserConfig,
) -> Result<Option<(Identifier, &'a str)>, ConversionError> {
    let trimmed = source.trim();
    let name_end = trimmed
        .char_indices()
        .take_while(|(_, character)| *character == '_' || character.is_alphanumeric())
        .last()
        .map_or(0, |(index, character)| index + character.len_utf8());
    if name_end == 0 {
        return Ok(None);
    }
    let rest = skip_host_trivia(&trimmed[name_end..], config)?;
    if !rest.starts_with('(') {
        return Ok(None);
    }
    let end = lang::find_matching_delimiter(rest, 0, '(', ')')?.ok_or_else(|| {
        ConversionError::InvalidClauseSyntax(
            "unbalanced selector extension property call".to_string(),
        )
    })?;
    if !skip_host_trivia(&rest[end + 1..], config)?.is_empty() {
        return Ok(None);
    }
    let argument = rest[1..end].trim();
    if argument.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(
            "extension property calls require at least one property".to_string(),
        ));
    }
    Ok(Some((
        name_from_selector(&trimmed[..name_end], config)?,
        argument,
    )))
}

fn parse_selector_named_form<'a>(
    source: &'a str,
    config: &ParserConfig,
) -> Result<(Identifier, Option<&'a str>), ConversionError> {
    let trimmed = source.trim();
    let name_end = trimmed
        .char_indices()
        .take_while(|(_, character)| *character == '_' || character.is_alphanumeric())
        .last()
        .map_or(0, |(index, character)| index + character.len_utf8());
    if name_end == 0 {
        return Err(ConversionError::InvalidClauseSyntax(format!(
            "selector trait name must be an identifier: {source}"
        )));
    }
    let name = name_from_selector(&trimmed[..name_end], config)?;
    let rest = skip_host_trivia(&trimmed[name_end..], config)?;
    if rest.is_empty() {
        return Ok((name, None));
    }
    if !rest.starts_with('(') {
        return Err(ConversionError::InvalidClauseSyntax(format!(
            "unexpected tokens after selector trait name: {source}"
        )));
    }
    let end = lang::find_matching_delimiter(rest, 0, '(', ')')?.ok_or_else(|| {
        ConversionError::InvalidClauseSyntax("unbalanced selector trait property list".to_string())
    })?;
    if !skip_host_trivia(&rest[end + 1..], config)?.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(format!(
            "unexpected suffix after selector trait: {source}"
        )));
    }
    let argument = rest[1..end].trim();
    if argument.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(
            "selector trait property list must not be empty".to_string(),
        ));
    }
    Ok((name, Some(argument)))
}

fn parse_user_selector(
    value: &str,
    config: &ParserConfig,
) -> Result<(Option<Expression>, Expression), ConversionError> {
    let inner = require_selector_braces(value, "user", config)?;

    if let Some(expr_body) = parse_selector_trait_call(inner, "condition", config)? {
        let (score, condition) = parse_scored_value(expr_body, config)?;
        let expr_text = condition.trim();
        if expr_text.is_empty() {
            return Err(ConversionError::InvalidClauseSyntax(
                "user condition requires an expression".to_string(),
            ));
        }
        Ok((score, Expression::new(expr_text, config)?))
    } else {
        Err(ConversionError::InvalidClauseSyntax(format!(
            "unknown user selector trait: {inner}"
        )))
    }
}

fn parse_constructs_selector(
    value: &str,
    config: &ParserConfig,
    source: &LogicalSource<'_>,
) -> Result<Vec<OmpSelectorConstruct>, ConversionError> {
    let mut constructs = Vec::new();
    let inner = require_selector_braces(value, "construct", config)?;

    for item in split_top_level_items(inner)? {
        let text = item.trim();
        if text.is_empty() {
            return Err(ConversionError::InvalidClauseSyntax(
                "construct selector entries must not be empty".to_string(),
            ));
        }

        if text
            .get(.."score".len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("score"))
        {
            return Err(ConversionError::InvalidClauseSyntax(
                "trait scores are not permitted in the construct selector set".to_string(),
            ));
        }

        let lexer_lang = map_host_language_to_lexer(config.host_language());
        let parser = crate::parser::openmp::parser().with_language(lexer_lang);
        let (directive, score) = parser
            .parse_construct_trait_ast_in_source(text, config, source)
            .map_err(|error| {
                ConversionError::InvalidClauseSyntax(format!(
                    "invalid construct selector trait: {error}"
                ))
            })?;
        constructs.push(OmpSelectorConstruct::new(directive, score));
    }

    if constructs.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(
            "construct selector requires at least one directive".to_string(),
        ));
    }
    Ok(constructs)
}

pub(crate) fn parse_scored_value<'a>(
    input: &'a str,
    config: &ParserConfig,
) -> Result<(Option<Expression>, &'a str), ConversionError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(
            "selector trait value must not be empty".to_string(),
        ));
    }

    let Some(prefix) = trimmed.get(.."score".len()) else {
        return Ok((None, trimmed));
    };
    if !prefix.eq_ignore_ascii_case("score") {
        return Ok((None, trimmed));
    }
    if !payload_keyword_eq(prefix, "score", config) {
        return Err(ConversionError::InvalidClauseSyntax(format!(
            "payload keyword {prefix:?} is case-sensitive in C and C++"
        )));
    }
    let after_keyword = &trimmed["score".len()..];
    if after_keyword
        .chars()
        .next()
        .is_some_and(|ch| ch == '_' || ch.is_ascii_alphanumeric())
    {
        return Ok((None, trimmed));
    }

    let after_keyword = after_keyword.trim_start();
    if !after_keyword.starts_with('(') {
        return Ok((None, trimmed));
    }
    let end = lang::find_matching_delimiter(after_keyword, 0, '(', ')')?.ok_or_else(|| {
        ConversionError::InvalidClauseSyntax("unbalanced selector score".to_string())
    })?;
    let score_text = after_keyword[1..end].trim();
    if score_text.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(
            "selector score expression must not be empty".to_string(),
        ));
    }
    let remainder = after_keyword[end + 1..].trim_start();
    let value = remainder.strip_prefix(':').ok_or_else(|| {
        ConversionError::InvalidClauseSyntax(
            "selector score must be followed by ':' and a trait value".to_string(),
        )
    })?;
    let value = value.trim();
    if value.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(
            "selector score requires a trait value".to_string(),
        ));
    }

    Ok((Some(Expression::new(score_text, config)?), value))
}

fn parse_selector_trait_value(
    input: &str,
    config: &ParserConfig,
) -> Result<OmpSelectorTraitValue, ConversionError> {
    let expression = Expression::new(input, config)?;
    match &expression.ast().kind {
        crate::host::ExprKind::Literal(crate::host::Literal::String(literal)) => {
            Ok(OmpSelectorTraitValue::StringLiteral(literal.clone()))
        }
        _ => match expression.ast().simple_identifier() {
            Some(name) => Ok(OmpSelectorTraitValue::Identifier(name.clone())),
            None => Err(ConversionError::InvalidClauseSyntax(format!(
                "selector trait value must be an identifier or string literal: {input}"
            ))),
        },
    }
}

fn require_selector_braces<'a>(
    value: &'a str,
    selector_name: &str,
    config: &ParserConfig,
) -> Result<&'a str, ConversionError> {
    let trimmed = value.trim();
    if !trimmed.starts_with('{') {
        return Err(ConversionError::InvalidClauseSyntax(format!(
            "{selector_name} selector requires '{{...}}'"
        )));
    }
    let end = lang::find_matching_delimiter(trimmed, 0, '{', '}')?.ok_or_else(|| {
        ConversionError::InvalidClauseSyntax(format!(
            "unbalanced braces in {selector_name} selector"
        ))
    })?;
    let suffix = skip_host_trivia(&trimmed[end + 1..], config)?;
    if !suffix.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(format!(
            "unexpected suffix after {selector_name} selector"
        )));
    }
    let inner = trimmed[1..end].trim();
    if inner.is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(format!(
            "{selector_name} selector must not be empty"
        )));
    }
    Ok(inner)
}

fn parse_selector_trait_call<'a>(
    input: &'a str,
    keyword: &str,
    config: &ParserConfig,
) -> Result<Option<&'a str>, ConversionError> {
    let Some(prefix) = input.get(..keyword.len()) else {
        return Ok(None);
    };
    if !prefix.eq_ignore_ascii_case(keyword) {
        return Ok(None);
    }
    if !payload_keyword_eq(prefix, keyword, config) {
        return Err(ConversionError::InvalidClauseSyntax(format!(
            "payload keyword {prefix:?} is case-sensitive in C and C++"
        )));
    }
    let rest = &input[keyword.len()..];
    if rest
        .chars()
        .next()
        .is_some_and(|ch| ch == '_' || ch.is_ascii_alphanumeric())
    {
        return Ok(None);
    }
    let argument = extract_paren_arg(rest)?.ok_or_else(|| {
        ConversionError::InvalidClauseSyntax(format!(
            "{keyword} selector trait requires exactly one parenthesized argument"
        ))
    })?;
    if argument.trim().is_empty() {
        return Err(ConversionError::InvalidClauseSyntax(format!(
            "{keyword} selector trait argument must not be empty"
        )));
    }
    Ok(Some(argument))
}

fn extract_paren_arg(input: &str) -> Result<Option<&str>, ConversionError> {
    let trimmed = input.trim();
    let Some(start) = trimmed.find('(') else {
        return Ok(None);
    };
    let end = lang::find_matching_delimiter(trimmed, start, '(', ')')?.ok_or_else(|| {
        ConversionError::InvalidClauseSyntax("unbalanced parenthesized argument".to_string())
    })?;
    if end + 1 == trimmed.len() {
        return Ok(Some(&trimmed[start + 1..end]));
    }
    Ok(None)
}

pub(crate) fn parse_memory_order(
    value: &str,
    config: &ParserConfig,
) -> Result<MemoryOrder, ConversionError> {
    let raw = value.trim();
    let keyword = payload_keyword(raw, config);
    match keyword.as_ref() {
        "seq_cst" => Ok(MemoryOrder::SeqCst),
        "acq_rel" => Ok(MemoryOrder::AcqRel),
        "release" => Ok(MemoryOrder::Release),
        "acquire" => Ok(MemoryOrder::Acquire),
        "relaxed" => Ok(MemoryOrder::Relaxed),
        _ => Err(ConversionError::InvalidClauseSyntax(format!(
            "Unknown memory order: {raw}"
        ))),
    }
}

pub(crate) fn split_top_level_items(input: &str) -> Result<Vec<&str>, ConversionError> {
    parse_variable_list(input).map_err(|error| {
        ConversionError::InvalidClauseSyntax(format!("malformed comma-separated list: {error:?}"))
    })
}

fn parse_optional_clause_expression(
    clause: &Clause<'_>,
    config: &ParserConfig,
    argument_name: &str,
) -> Result<Option<Expression>, ConversionError> {
    match &clause.kind {
        ClauseKind::Bare => Ok(None),
        ClauseKind::Parenthesized(content) => {
            let content = content.as_ref().trim();
            if content.is_empty() {
                return Err(ConversionError::InvalidClauseSyntax(format!(
                    "{argument_name} requires a non-empty expression"
                )));
            }
            Ok(Some(parse_single_clause_expression(
                content,
                config,
                argument_name,
            )?))
        }
        ClauseKind::FlushMemoryOrderArgument(_) => Err(ConversionError::InvalidClauseSyntax(
            format!("{argument_name} expects a bare clause or one parenthesized expression"),
        )),
    }
}

pub(super) fn parse_omp_clause(
    clause: &Clause<'_>,
    directive_kind: OmpDirectiveKind,
    config: &ParserConfig,
    source: &LogicalSource<'_>,
) -> Result<ClauseArgument, ConversionError> {
    let name = match lookup_clause_name(clause.name.as_ref()) {
        ClauseName::Update if directive_kind == OmpDirectiveKind::Depobj => {
            ClauseName::DepobjUpdate
        }
        name => name,
    };
    if let Ok(kind) = OmpClauseKind::try_from(name.clone())
        && kind != OmpClauseKind::ExtImplementationDefinedRequirement
        && !holds_directives(kind, directive_kind)
    {
        return Ok(parse_clause_argument(
            kind,
            directive_kind,
            &clause.kind,
            config,
        )?);
    }
    let mut construct = None;
    let mut argument = clause.kind.clone();
    if let (Ok(kind), ClauseKind::Parenthesized(Cow::Borrowed(whole))) =
        (OmpClauseKind::try_from(name.clone()), &clause.kind)
        && let Some((named, rest)) = split_construct(kind, directive_kind, whole, config)?
    {
        construct = Some(named);
        argument = ClauseKind::Parenthesized(Cow::Borrowed(rest));
    }
    let clause = &Clause {
        name: clause.name.clone(),
        kind: argument,
    };
    let mut alias = None;
    let data = match name {
        ClauseName::Apply => parse_apply_clause_data(clause, config, source)?,
        ClauseName::When | ClauseName::Otherwise | ClauseName::Match => {
            parse_metadirective_selector(clause, config, source)?
        }
        ClauseName::Default => {
            alias = Some(OmpClauseSourceAlias::MetadirectiveDefault);
            parse_default_directive(clause, config, source)?
        }
        _ => parse_implementation_defined_requirement(clause, directive_kind, config)?,
    };
    Ok(ClauseArgument {
        data,
        construct,
        alias,
    })
}

fn parse_apply_clause_data(
    clause: &Clause<'_>,
    config: &ParserConfig,
    source: &LogicalSource<'_>,
) -> Result<ClauseData, ConversionError> {
    let ClauseKind::Parenthesized(content) = &clause.kind else {
        return Err(ConversionError::InvalidClauseSyntax(
            "apply clause requires parenthesized content".to_string(),
        ));
    };
    let (loop_modifier, applied_directives) =
        parse_apply_clause(content.as_ref().trim(), config, source)?;
    Ok(ClauseData::Apply {
        loop_modifier,
        applied_directives,
    })
}

fn parse_default_directive(
    clause: &Clause<'_>,
    config: &ParserConfig,
    source: &LogicalSource<'_>,
) -> Result<ClauseData, ConversionError> {
    let ClauseKind::Parenthesized(content) = &clause.kind else {
        return Err(ConversionError::InvalidClauseSyntax(
            "default clause requires parenthesized content".to_string(),
        ));
    };
    let kind_str = content.as_ref().trim();
    let directive = parse_nested_directive(kind_str, config, source)?.ok_or_else(|| {
        ConversionError::InvalidClauseSyntax(format!(
            "Unrecognized default clause content: {kind_str}"
        ))
    })?;
    let selector = OmpSelector::new(Vec::new(), Some(Box::new(directive)))
        .map_err(|error| ConversionError::InvalidClauseSyntax(error.to_string()))?;
    Ok(ClauseData::MetadirectiveSelector {
        kind: OmpClauseKind::Otherwise,
        selector: Box::new(selector),
    })
}

fn parse_implementation_defined_requirement(
    clause: &Clause<'_>,
    directive_kind: OmpDirectiveKind,
    config: &ParserConfig,
) -> Result<ClauseData, ConversionError> {
    let clause_name = clause.name.as_ref();
    match lookup_clause_name(clause_name) {
        ClauseName::ExtImplementationDefinedRequirement => match &clause.kind {
            ClauseKind::Bare => Ok(ClauseData::Requirement {
                requirement: RequireModifier::ExtImplementationDefinedRequirement(None),
                required: None,
            }),
            ClauseKind::Parenthesized(content) => {
                let value = content.as_ref().trim();
                if value.is_empty() {
                    return Err(ConversionError::InvalidClauseSyntax(
                        "ext_implementation_defined_requirement parentheses require a value"
                            .to_string(),
                    ));
                }
                Ok(ClauseData::Requirement {
                    requirement: RequireModifier::ExtImplementationDefinedRequirement(Some(
                        Identifier::new(value)?,
                    )),
                    required: None,
                })
            }
            _ => Err(ConversionError::InvalidClauseSyntax(
                "ext_implementation_defined_requirement clause expects bare or one parenthesized value"
                    .to_string(),
            )),
        },

        ClauseName::Other(name)
            if directive_kind == OmpDirectiveKind::Requires
                && name.to_ascii_lowercase().starts_with("ext_") =>
        {
            let implementation = name
                .get("ext_".len()..)
                .filter(|name| !name.is_empty())
                .ok_or_else(|| {
                    ConversionError::InvalidClauseSyntax(
                        "implementation-defined requirement needs a name after ext_".to_string(),
                    )
                })?;
            Ok(ClauseData::Requirement {
                requirement: RequireModifier::ExtImplementationDefinedRequirement(Some(
                    Identifier::new(implementation)?,
                )),
                required: parse_optional_clause_expression(clause, config, "required")?,
            })
        }

        _ => Err(ConversionError::UnknownClause(format!(
            "{clause_name:?} ({:?})",
            clause.kind
        ))),
    }
}
