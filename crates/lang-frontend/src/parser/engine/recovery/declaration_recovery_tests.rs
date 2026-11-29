use super::super::boundary::DeclarationStops;
use super::super::class::ClassifierHeaderOwner;
use super::declaration_recovery::{
    RecoveryTokenEffect, can_push_paired_group_closer, classify_recovery_token_effect,
    may_pair_recovery_group, recovery_delimiter_shield_flags, recovery_owner_baseline,
    recovery_should_accept_soft_comma, recovery_should_stop_at_eof_or_proven_closer,
    supertype_header_owner,
};
use crate::lexer::{InvalidKind, LexemeKind, Symbol, TokenKind, lex};
use crate::parser::parse_file;
use crate::parser::trial::{CallTrial, RecoveryTypeListAction, recovery_type_list_action};
use crate::source::SourceMap;

#[test]
fn declaration_recovery_owner_and_pairing_helpers_match_contract() {
    assert!(matches!(
        supertype_header_owner(DeclarationStops::EMPTY),
        ClassifierHeaderOwner::Declaration
    ));
    assert!(matches!(
        supertype_header_owner(DeclarationStops::EMPTY.with(DeclarationStops::CLASS_FILE)),
        ClassifierHeaderOwner::File
    ));
    assert!(matches!(
        supertype_header_owner(DeclarationStops::EMPTY.with(DeclarationStops::CLASS_MEMBER)),
        ClassifierHeaderOwner::Member
    ));
    assert!(matches!(
        supertype_header_owner(
            DeclarationStops::EMPTY
                .with(DeclarationStops::CLASS_FILE | DeclarationStops::CLASS_MEMBER)
        ),
        ClassifierHeaderOwner::File
    ));

    assert_eq!(recovery_owner_baseline(None), 0);
    assert_eq!(recovery_owner_baseline(Some(3)), 3);

    assert!(recovery_should_stop_at_eof_or_proven_closer(
        LexemeKind::Eof,
        1,
        None
    ));
    assert!(recovery_should_stop_at_eof_or_proven_closer(
        LexemeKind::Token(TokenKind::Identifier),
        5,
        Some(5)
    ));
    assert!(!recovery_should_stop_at_eof_or_proven_closer(
        LexemeKind::Token(TokenKind::Identifier),
        4,
        Some(5)
    ));

    assert_eq!(
        recovery_delimiter_shield_flags(true, false, true, Some(Symbol::Greater)),
        (true, true)
    );
    assert_eq!(
        recovery_delimiter_shield_flags(true, true, false, Some(Symbol::Greater)),
        (false, false)
    );

    assert!(!recovery_should_accept_soft_comma(
        true,
        Some(Symbol::Comma)
    ));
    assert!(recovery_should_accept_soft_comma(
        false,
        Some(Symbol::Comma)
    ));
    assert!(recovery_should_accept_soft_comma(
        true,
        Some(Symbol::Semicolon)
    ));

    assert!(may_pair_recovery_group(
        true,
        true,
        false,
        DeclarationStops::EMPTY,
        Some(Symbol::LeftParen)
    ));
    assert!(!may_pair_recovery_group(
        true,
        true,
        false,
        DeclarationStops::EMPTY,
        Some(Symbol::LeftBrace)
    ));
    assert!(may_pair_recovery_group(
        false,
        false,
        true,
        DeclarationStops::EMPTY.with(DeclarationStops::GREATER),
        Some(Symbol::LeftBrace)
    ));

    assert!(can_push_paired_group_closer(5, Some(10), Some(8)));
    assert!(!can_push_paired_group_closer(8, Some(10), Some(8)));
    assert!(!can_push_paired_group_closer(10, Some(10), None));
}

#[test]
fn recovery_type_list_action_and_token_effect_match_contract() {
    assert_eq!(
        recovery_type_list_action(
            Some(CallTrial::Match {
                closing_raw: 7,
                suffix_raw: 8,
                additional_depth: 1,
            }),
            false
        ),
        RecoveryTypeListAction::Found(7)
    );
    assert_eq!(
        recovery_type_list_action(
            Some(CallTrial::NoMatch {
                additional_depth: 1,
                closed_list_raw: Some(9),
            }),
            false
        ),
        RecoveryTypeListAction::Found(9)
    );
    assert_eq!(
        recovery_type_list_action(
            Some(CallTrial::NoMatch {
                additional_depth: 1,
                closed_list_raw: None,
            }),
            true
        ),
        RecoveryTypeListAction::FallbackPoisonScan
    );
    assert_eq!(
        recovery_type_list_action(
            Some(CallTrial::NoMatch {
                additional_depth: 1,
                closed_list_raw: None,
            }),
            false
        ),
        RecoveryTypeListAction::None
    );
    assert_eq!(
        recovery_type_list_action(None, true),
        RecoveryTypeListAction::None
    );

    assert_eq!(
        classify_recovery_token_effect(LexemeKind::Token(TokenKind::StringStart)),
        RecoveryTokenEffect::PushStringOwner
    );
    assert_eq!(
        classify_recovery_token_effect(LexemeKind::Token(TokenKind::StringEnd)),
        RecoveryTokenEffect::PopStringOwner
    );
    assert_eq!(
        classify_recovery_token_effect(LexemeKind::Token(TokenKind::InterpolationStart)),
        RecoveryTokenEffect::PushInterpolationOwner
    );
    assert_eq!(
        classify_recovery_token_effect(LexemeKind::Token(TokenKind::InterpolationEnd)),
        RecoveryTokenEffect::PopInterpolationOwner
    );
    assert_eq!(
        classify_recovery_token_effect(LexemeKind::Invalid(InvalidKind::InvalidStringEscape)),
        RecoveryTokenEffect::MarkStringPoison
    );
    assert_eq!(
        classify_recovery_token_effect(LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen))),
        RecoveryTokenEffect::PushDelimiter(Symbol::RightParen)
    );
    assert_eq!(
        classify_recovery_token_effect(LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBracket))),
        RecoveryTokenEffect::PushDelimiter(Symbol::RightBracket)
    );
    assert_eq!(
        classify_recovery_token_effect(LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace))),
        RecoveryTokenEffect::PushDelimiter(Symbol::RightBrace)
    );
    assert_eq!(
        classify_recovery_token_effect(LexemeKind::Token(TokenKind::Identifier)),
        RecoveryTokenEffect::NoOp
    );
}

#[test]
fn production_declaration_recovery_recovers_after_damaged_supertype_and_parses_next_root() {
    let mut sources = SourceMap::new();
    let source_id = sources
        .add_source(
            "decl_recovery.ko",
            "class Broken : Base<Int, ???> (1, 2)\nfun healthy(): Int { 1 }",
        )
        .expect("source should register");
    let lexed = lex(&sources, source_id).expect("lex should succeed");
    let parsed = parse_file(&sources, &lexed).expect("parse_file should succeed");
    assert!(!parsed.diagnostics.is_empty());
    assert_eq!(parsed.roots.len(), 2);
}
