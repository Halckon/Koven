//! Shared pure kernels for the declaration token recovery loop (`SPEC-0528`).

use super::super::boundary::DeclarationStops;
use super::super::class::ClassifierHeaderOwner;
use crate::lexer::{InvalidKind, LexemeKind, Symbol, TokenKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RecoveryTokenEffect {
    PushStringOwner,
    PopStringOwner,
    PushInterpolationOwner,
    PopInterpolationOwner,
    MarkStringPoison,
    PushDelimiter(Symbol),
    NoOp,
}

pub(super) const fn supertype_header_owner(stops: DeclarationStops) -> ClassifierHeaderOwner {
    if stops.has_class_file_boundary() {
        ClassifierHeaderOwner::File
    } else if stops.stops_at_class_member() {
        ClassifierHeaderOwner::Member
    } else {
        ClassifierHeaderOwner::Declaration
    }
}

pub(super) const fn recovery_should_stop_at_eof_or_proven_closer(
    kind: LexemeKind,
    raw_index: usize,
    proven_type_closer: Option<usize>,
) -> bool {
    matches!(kind, LexemeKind::Eof)
        || matches!(proven_type_closer, Some(closer) if closer == raw_index)
}

pub(super) const fn recovery_owner_baseline(top_owner_depth: Option<usize>) -> usize {
    match top_owner_depth {
        Some(depth) => depth,
        None => 0,
    }
}

pub(super) const fn recovery_delimiter_shield_flags(
    supertype_suffix: bool,
    proven_groups: bool,
    paired_groups_non_empty: bool,
    symbol: Option<Symbol>,
) -> (bool, bool) {
    let nested_greater = matches!(symbol, Some(Symbol::Greater)) && paired_groups_non_empty;
    let protected_suffix = (supertype_suffix || proven_groups) && paired_groups_non_empty;
    (nested_greater, protected_suffix)
}

pub(super) const fn recovery_should_accept_soft_comma(
    unclosed_angle: bool,
    symbol: Option<Symbol>,
) -> bool {
    !unclosed_angle || !matches!(symbol, Some(Symbol::Comma))
}

pub(super) const fn may_pair_recovery_group(
    supertype_suffix: bool,
    paired_groups_empty: bool,
    has_file_angle: bool,
    stops: DeclarationStops,
    symbol: Option<Symbol>,
) -> bool {
    let may_pair_suffix_group = supertype_suffix
        && paired_groups_empty
        && matches!(symbol, Some(Symbol::LeftParen | Symbol::LeftBracket));
    let may_pair_type_parameter_group = has_file_angle
        && stops.has_greater()
        && matches!(
            symbol,
            Some(Symbol::LeftParen | Symbol::LeftBracket | Symbol::LeftBrace)
        );
    may_pair_suffix_group || may_pair_type_parameter_group
}

pub(super) const fn can_push_paired_group_closer(
    closer: usize,
    proven_type_closer: Option<usize>,
    outer_closer: Option<usize>,
) -> bool {
    let within_proven_limit = match proven_type_closer {
        Some(limit) => closer < limit,
        None => true,
    };
    let strictly_inside_outer = match outer_closer {
        Some(outer) => closer < outer,
        None => true,
    };
    within_proven_limit && strictly_inside_outer
}

pub(super) const fn classify_recovery_token_effect(kind: LexemeKind) -> RecoveryTokenEffect {
    match kind {
        LexemeKind::Token(TokenKind::StringStart) => RecoveryTokenEffect::PushStringOwner,
        LexemeKind::Token(TokenKind::StringEnd) => RecoveryTokenEffect::PopStringOwner,
        LexemeKind::Token(TokenKind::InterpolationStart) => {
            RecoveryTokenEffect::PushInterpolationOwner
        }
        LexemeKind::Token(TokenKind::InterpolationEnd) => {
            RecoveryTokenEffect::PopInterpolationOwner
        }
        LexemeKind::Invalid(InvalidKind::InvalidStringEscape) => {
            RecoveryTokenEffect::MarkStringPoison
        }
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => {
            RecoveryTokenEffect::PushDelimiter(Symbol::RightParen)
        }
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBracket)) => {
            RecoveryTokenEffect::PushDelimiter(Symbol::RightBracket)
        }
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace)) => {
            RecoveryTokenEffect::PushDelimiter(Symbol::RightBrace)
        }
        _ => RecoveryTokenEffect::NoOp,
    }
}
