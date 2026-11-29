//! Share same-line selector suffix scans across possible recovery boundaries.

use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GroupedSelectorFollowerAction {
    CheckSameLine,
    Continue,
    CheckPostfixOrInfix,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GroupSelectorTokenAction {
    Reject,
    SkipGroup,
    SkipSuperMember,
    CheckTypedCall,
    SkipString,
    CheckCastOrTypeTest,
}

pub(super) const fn compound_scan_should_pop_on_leave_then(
    else_depth: usize,
    candidate_depth: usize,
) -> bool {
    else_depth > 0 && candidate_depth >= else_depth
}

pub(super) const fn compound_scan_arrow_boundary(
    last_candidate: Option<(usize, usize)>,
    else_depth: usize,
) -> Option<usize> {
    match last_candidate {
        Some((raw, depth)) if depth == else_depth => Some(raw),
        _ => None,
    }
}

pub(super) const fn compound_scan_publish_entry(boundary: Option<usize>, raw: usize) -> bool {
    matches!(boundary, Some(bound) if bound == raw)
}

pub(super) const fn is_separated_group_opener(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Symbol(Symbol::LeftParen | Symbol::LeftBrace)
    )
}

pub(super) const fn grouped_selector_follower_action(
    kind: LexemeKind,
) -> GroupedSelectorFollowerAction {
    match kind {
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace)) => {
            GroupedSelectorFollowerAction::CheckSameLine
        }
        LexemeKind::Token(TokenKind::Symbol(Symbol::Comma)) => {
            GroupedSelectorFollowerAction::Continue
        }
        _ => GroupedSelectorFollowerAction::CheckPostfixOrInfix,
    }
}

pub(super) const fn group_selector_opener_always_valid(kind: LexemeKind) -> bool {
    matches!(
        kind,
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace))
    )
}

pub(super) const fn group_selector_index_step(
    index: usize,
    closer: usize,
    nonempty: bool,
) -> Option<bool> {
    if index == closer {
        Some(nonempty)
    } else if index > closer {
        Some(false)
    } else {
        None
    }
}

pub(super) const fn group_selector_token_action(kind: LexemeKind) -> GroupSelectorTokenAction {
    match kind {
        LexemeKind::Token(TokenKind::Symbol(
            Symbol::Comma | Symbol::Semicolon | Symbol::Arrow | Symbol::Ampersand,
        )) => GroupSelectorTokenAction::Reject,
        LexemeKind::Token(TokenKind::Symbol(
            Symbol::LeftParen | Symbol::LeftBracket | Symbol::LeftBrace,
        )) => GroupSelectorTokenAction::SkipGroup,
        LexemeKind::Token(TokenKind::Keyword(Keyword::Super)) => {
            GroupSelectorTokenAction::SkipSuperMember
        }
        LexemeKind::Token(TokenKind::Symbol(Symbol::Less)) => {
            GroupSelectorTokenAction::CheckTypedCall
        }
        LexemeKind::Token(TokenKind::StringStart) => GroupSelectorTokenAction::SkipString,
        _ => GroupSelectorTokenAction::CheckCastOrTypeTest,
    }
}

pub(super) struct CompoundScan {
    first: usize,
    pending: Vec<(usize, usize)>,
    rejected: Vec<usize>,
    boundary: Option<usize>,
    collect: bool,
}

impl CompoundScan {
    pub(super) fn new(first: usize) -> Self {
        Self {
            first,
            pending: vec![(first, 0)],
            rejected: Vec::new(),
            boundary: None,
            collect: true,
        }
    }

    pub(super) fn collecting(&self) -> bool {
        self.collect
    }

    pub(super) fn add_candidate(&mut self, raw: usize, else_depth: usize) {
        self.pending.push((raw, else_depth));
    }

    pub(super) fn leave_then(&mut self, else_depth: usize) {
        if else_depth == 0 {
            return;
        }
        // This else belongs to an if before every candidate at this depth.
        while self
            .pending
            .last()
            .is_some_and(|(_, depth)| compound_scan_should_pop_on_leave_then(else_depth, *depth))
        {
            if let Some((raw, _)) = self.pending.pop() {
                self.rejected.push(raw);
            }
        }
    }

    pub(super) fn leave_body_expression(&mut self) {
        // A comma can continue a selector, but not its preceding arm body.
        self.collect = false;
    }

    pub(super) fn reach_arrow(&mut self, else_depth: usize) {
        self.boundary = compound_scan_arrow_boundary(self.pending.last().copied(), else_depth);
    }

    pub(super) fn publish(
        self,
        body: WhenEntryBody,
        suffixes: &mut HashMap<(usize, WhenEntryBody), bool>,
    ) -> bool {
        suffixes.extend(self.rejected.into_iter().map(|raw| ((raw, body), false)));
        suffixes.extend(
            self.pending
                .into_iter()
                .map(|(raw, _)| ((raw, body), compound_scan_publish_entry(self.boundary, raw))),
        );
        compound_scan_publish_entry(self.boundary, self.first)
    }
}

impl Parser<'_> {
    pub(super) fn separated_group_suffix(
        &self,
        opener: usize,
        kind: TokenKind,
    ) -> Result<Option<usize>, ParserInternalError> {
        if !is_separated_group_opener(kind) {
            return Ok(None);
        }
        let Some(closer) = self.lexical_recoveries.group_closer(self.lexed, opener) else {
            return Ok(None);
        };
        let Some((_, follower)) = self.selector_token(closer + 1) else {
            return Ok(None);
        };
        let group_end = self.lexed.lexemes()[closer].span().end();
        let can_end_at_arrow = follower.kind()
            == LexemeKind::Token(TokenKind::Symbol(Symbol::Arrow))
            || self.grouped_selector_can_continue(group_end, follower)?;
        Ok((can_end_at_arrow && self.group_can_be_selector(opener, closer)?).then_some(closer + 1))
    }

    pub(super) fn grouped_selector_can_continue(
        &self,
        group_end: usize,
        follower: Lexeme,
    ) -> Result<bool, ParserInternalError> {
        match grouped_selector_follower_action(follower.kind()) {
            GroupedSelectorFollowerAction::CheckSameLine => {
                Ok(!self.gap_has_line_break(group_end, follower.span().start())?)
            }
            GroupedSelectorFollowerAction::Continue => Ok(true),
            GroupedSelectorFollowerAction::CheckPostfixOrInfix => {
                Ok(Self::is_postfix_start_token(follower) || self.infix_rule(follower)?.is_some())
            }
        }
    }

    pub(super) fn group_can_be_selector(
        &self,
        opener: usize,
        closer: usize,
    ) -> Result<bool, ParserInternalError> {
        let shapes = &self.lexical_recoveries.when_group_shapes;
        if let Some(&shape) = shapes.borrow().get(&opener) {
            return Ok(shape);
        }
        // Nested control bodies can all stop at the same paired selector.
        let shape = self.scan_group_selector_shape(opener, closer)?;
        shapes.borrow_mut().insert(opener, shape);
        Ok(shape)
    }

    fn scan_group_selector_shape(
        &self,
        opener: usize,
        closer: usize,
    ) -> Result<bool, ParserInternalError> {
        let lexemes = self.lexed.lexemes();
        if group_selector_opener_always_valid(lexemes[opener].kind()) {
            return Ok(true);
        }
        let mut raw = opener + 1;
        let mut nonempty = false;
        while let Some((index, token)) = self.selector_token(raw) {
            if let Some(done) = group_selector_index_step(index, closer, nonempty) {
                return Ok(done);
            }
            nonempty = true;
            raw = index + 1;
            match group_selector_token_action(token.kind()) {
                GroupSelectorTokenAction::Reject => {
                    return Ok(false);
                }
                GroupSelectorTokenAction::SkipGroup => {
                    let Some(end) = self.lexical_recoveries.group_closer(self.lexed, index) else {
                        return Ok(false);
                    };
                    raw = end + 1;
                }
                GroupSelectorTokenAction::SkipSuperMember => {
                    let Some(end) = self.selector_super_member(raw) else {
                        return Ok(false);
                    };
                    raw = end;
                }
                GroupSelectorTokenAction::CheckTypedCall => {
                    if let Some(CallTrial::Match {
                        closing_raw,
                        suffix_raw,
                        ..
                    }) = self.strict_trials.trial_at_raw(index)?
                        && self.typed_call_suffix_continues(closing_raw, suffix_raw)?
                    {
                        raw = closing_raw + 1;
                    }
                }
                GroupSelectorTokenAction::SkipString => {
                    let Some(end) = self.lexical_recoveries.string_owner_closer(index) else {
                        return Ok(false);
                    };
                    raw = end + 1;
                }
                GroupSelectorTokenAction::CheckCastOrTypeTest => {
                    if matches!(
                        self.infix_rule(token)?.map(|rule| rule.kind),
                        Some(InfixKind::Cast(_) | InfixKind::TypeTest { .. })
                    ) {
                        let Some(end) = self.strict_trials.type_end(raw) else {
                            return Ok(false);
                        };
                        raw = end;
                    }
                }
            }
        }
        Ok(false)
    }
}
