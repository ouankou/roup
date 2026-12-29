//! Lists in the clauses of OpenACC.

use crate::ir::{ClauseItem, ConversionError, ParserConfig, lang};
use crate::parser::clause::parse_variable_list;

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

pub(crate) fn split_top_level_items(input: &str) -> Result<Vec<&str>, ConversionError> {
    parse_variable_list(input).map_err(|error| {
        ConversionError::InvalidClauseSyntax(format!("malformed comma-separated list: {error:?}"))
    })
}
