//! `uses_allocators`

use super::{ClauseError, ParseError, Parser};
use crate::host::TokenKind;
use crate::ir::{
    Expression, OmpClausePayload, OmpMemorySpace, UsesAllocatorBuiltin, UsesAllocatorKind,
    UsesAllocatorSourceSyntax, UsesAllocatorSpec, Variable,
};
use crate::keyword::Keyword;

impl Parser<'_> {
    /// `[modifiers :] allocator; …`, or `allocator[(traits)], …` as before
    /// OpenMP 5.2
    pub(super) fn uses_allocators(&mut self) -> Result<OmpClausePayload, ParseError> {
        let is_list =
            !self.at_modifiers() && !self.kinds().any(|kind| *kind == TokenKind::Semicolon);
        if is_list {
            return Ok(OmpClausePayload::UsesAllocators {
                allocators: self.list(Self::allocator_with_traits)?,
            });
        }
        let mut allocators = vec![self.modified_allocator()?];
        while self.eat(&TokenKind::Semicolon) {
            allocators.push(self.modified_allocator()?);
        }
        Ok(OmpClausePayload::UsesAllocators { allocators })
    }

    fn allocator_with_traits(&mut self) -> Result<UsesAllocatorSpec, ParseError> {
        let needless = self.invalid_clause(ClauseError::TraitsOfPredefinedAllocator);
        let allocator = self.used_allocator()?;
        let traits = if self.at(&TokenKind::LeftParen) {
            Some(self.parenthesized(Self::allocator_traits)?)
        } else {
            None
        };
        if traits.is_some() && matches!(allocator, UsesAllocatorKind::Builtin(_)) {
            return Err(needless);
        }
        Ok(UsesAllocatorSpec::new(
            allocator,
            traits,
            None,
            UsesAllocatorSourceSyntax::Historical,
        ))
    }

    fn modified_allocator(&mut self) -> Result<UsesAllocatorSpec, ParseError> {
        let needless = self.invalid_clause(ClauseError::TraitsOfPredefinedAllocator);
        let mut traits = None;
        let mut memspace = None;
        if self.at_modifiers() {
            self.list(|parser| {
                if parser.at_call_of(Keyword::Traits) {
                    parser.set(&mut traits, |parser| {
                        parser.advance();
                        parser.parenthesized(Self::allocator_traits)
                    })
                } else if parser.at_call_of(Keyword::Memspace) {
                    parser.set(&mut memspace, |parser| {
                        parser.advance();
                        parser.parenthesized(Self::memory_space)
                    })
                } else {
                    Err(parser.unexpected("`traits(…)` or `memspace(…)`"))
                }
            })?;
            self.expect(&TokenKind::Colon)?;
        }
        let allocator = self.used_allocator()?;
        if (traits.is_some() || memspace.is_some())
            && matches!(allocator, UsesAllocatorKind::Builtin(_))
        {
            return Err(needless);
        }
        Ok(UsesAllocatorSpec::new(
            allocator,
            traits,
            memspace,
            UsesAllocatorSourceSyntax::Modifier,
        ))
    }

    fn used_allocator(&mut self) -> Result<UsesAllocatorKind, ParseError> {
        let builtin = match self.kind().keyword() {
            Some(Keyword::OmpNullAllocator) => UsesAllocatorBuiltin::Null,
            Some(Keyword::OmpDefaultMemAlloc) => UsesAllocatorBuiltin::Default,
            Some(Keyword::OmpLargeCapMemAlloc) => UsesAllocatorBuiltin::LargeCap,
            Some(Keyword::OmpConstMemAlloc) => UsesAllocatorBuiltin::Const,
            Some(Keyword::OmpHighBwMemAlloc) => UsesAllocatorBuiltin::HighBw,
            Some(Keyword::OmpLowLatMemAlloc) => UsesAllocatorBuiltin::LowLat,
            Some(Keyword::OmpCgroupMemAlloc) => UsesAllocatorBuiltin::Cgroup,
            Some(Keyword::OmpPteamMemAlloc) => UsesAllocatorBuiltin::Pteam,
            Some(Keyword::OmpThreadMemAlloc) => UsesAllocatorBuiltin::Thread,
            _ => {
                return Ok(UsesAllocatorKind::Custom(
                    self.identifier("name of an allocator")?,
                ));
            }
        };
        self.advance();
        Ok(UsesAllocatorKind::Builtin(builtin))
    }

    fn allocator_traits(&mut self) -> Result<Expression, ParseError> {
        let error = self.unexpected("array of traits");
        let traits = self.value()?;
        if Variable::from_expression(traits.clone()).is_err() {
            return Err(error);
        }
        Ok(traits)
    }

    fn memory_space(&mut self) -> Result<OmpMemorySpace, ParseError> {
        self.choice(
            "predefined memory space",
            &[
                (Keyword::OmpDefaultMemSpace, OmpMemorySpace::Default),
                (Keyword::OmpLargeCapMemSpace, OmpMemorySpace::LargeCap),
                (Keyword::OmpConstMemSpace, OmpMemorySpace::Const),
                (Keyword::OmpHighBwMemSpace, OmpMemorySpace::HighBw),
                (Keyword::OmpLowLatMemSpace, OmpMemorySpace::LowLat),
            ],
        )
    }
}
