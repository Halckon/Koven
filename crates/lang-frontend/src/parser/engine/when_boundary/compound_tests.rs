use super::WhenEntryBody;
use super::compound::{
    CompoundScan, GroupSelectorTokenAction, GroupedSelectorFollowerAction,
    compound_scan_arrow_boundary, compound_scan_publish_entry,
    compound_scan_should_pop_on_leave_then, group_selector_index_step,
    group_selector_opener_always_valid, group_selector_token_action,
    grouped_selector_follower_action, is_separated_group_opener,
};
use crate::lexer::{Keyword, LexemeKind, Symbol, TokenKind, lex};
use crate::parser::parse_block;
use crate::source::SourceMap;
use std::collections::HashMap;

#[test]
fn compound_scan_preserves_first_and_publishes_exact_boundary() {
    let mut scan = CompoundScan::new(10);
    assert!(scan.collecting());
    scan.add_candidate(20, 1);
    scan.add_candidate(30, 2);
    scan.leave_then(0);
    scan.leave_then(2);
    scan.leave_body_expression();
    assert!(!scan.collecting());
    scan.reach_arrow(1);

    let mut suffixes = HashMap::new();
    let matched_first = scan.publish(WhenEntryBody::WithoutSubject, &mut suffixes);
    assert!(!matched_first);
    assert_eq!(
        suffixes.get(&(30, WhenEntryBody::WithoutSubject)),
        Some(&false)
    );
    assert_eq!(
        suffixes.get(&(20, WhenEntryBody::WithoutSubject)),
        Some(&true)
    );
    assert_eq!(
        suffixes.get(&(10, WhenEntryBody::WithoutSubject)),
        Some(&false)
    );

    let mut first_scan = CompoundScan::new(5);
    first_scan.add_candidate(12, 1);
    first_scan.leave_then(1);
    first_scan.reach_arrow(0);
    let mut first_suffixes = HashMap::new();
    assert!(first_scan.publish(WhenEntryBody::WithSubject, &mut first_suffixes));
    assert_eq!(
        first_suffixes.get(&(5, WhenEntryBody::WithSubject)),
        Some(&true)
    );
    assert_eq!(
        first_suffixes.get(&(12, WhenEntryBody::WithSubject)),
        Some(&false)
    );

    assert!(!compound_scan_should_pop_on_leave_then(0, 0));
    assert!(compound_scan_should_pop_on_leave_then(1, 1));
    assert!(!compound_scan_should_pop_on_leave_then(2, 1));
    assert_eq!(compound_scan_arrow_boundary(Some((7, 2)), 2), Some(7));
    assert_eq!(compound_scan_arrow_boundary(Some((7, 1)), 2), None);
    assert!(compound_scan_publish_entry(Some(7), 7));
    assert!(!compound_scan_publish_entry(Some(7), 8));
}

#[test]
fn separated_group_and_selector_token_classifiers_match_contract() {
    assert!(is_separated_group_opener(TokenKind::Symbol(
        Symbol::LeftParen
    )));
    assert!(is_separated_group_opener(TokenKind::Symbol(
        Symbol::LeftBrace
    )));
    assert!(!is_separated_group_opener(TokenKind::Symbol(
        Symbol::LeftBracket
    )));

    assert_eq!(
        grouped_selector_follower_action(LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace))),
        GroupedSelectorFollowerAction::CheckSameLine
    );
    assert_eq!(
        grouped_selector_follower_action(LexemeKind::Token(TokenKind::Symbol(Symbol::Comma))),
        GroupedSelectorFollowerAction::Continue
    );
    assert_eq!(
        grouped_selector_follower_action(LexemeKind::Token(TokenKind::Symbol(Symbol::Plus))),
        GroupedSelectorFollowerAction::CheckPostfixOrInfix
    );

    assert!(group_selector_opener_always_valid(LexemeKind::Token(
        TokenKind::Symbol(Symbol::LeftBrace)
    )));
    assert!(!group_selector_opener_always_valid(LexemeKind::Token(
        TokenKind::Symbol(Symbol::LeftParen)
    )));

    assert_eq!(group_selector_index_step(5, 5, true), Some(true));
    assert_eq!(group_selector_index_step(5, 5, false), Some(false));
    assert_eq!(group_selector_index_step(6, 5, true), Some(false));
    assert_eq!(group_selector_index_step(4, 5, true), None);

    assert_eq!(
        group_selector_token_action(LexemeKind::Token(TokenKind::Symbol(Symbol::Comma))),
        GroupSelectorTokenAction::Reject
    );
    assert_eq!(
        group_selector_token_action(LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBracket))),
        GroupSelectorTokenAction::SkipGroup
    );
    assert_eq!(
        group_selector_token_action(LexemeKind::Token(TokenKind::Keyword(Keyword::Super))),
        GroupSelectorTokenAction::SkipSuperMember
    );
    assert_eq!(
        group_selector_token_action(LexemeKind::Token(TokenKind::Symbol(Symbol::Less))),
        GroupSelectorTokenAction::CheckTypedCall
    );
    assert_eq!(
        group_selector_token_action(LexemeKind::Token(TokenKind::StringStart)),
        GroupSelectorTokenAction::SkipString
    );
    assert_eq!(
        group_selector_token_action(LexemeKind::Token(TokenKind::Identifier)),
        GroupSelectorTokenAction::CheckCastOrTypeTest
    );
}

#[test]
fn production_when_compound_recovery_splits_same_line_grouped_selector() {
    let mut sources = SourceMap::new();
    let source_id = sources
        .add_source(
            "when_compound_recovery.ko",
            "{ when { false -> produce(1) (true) && flag -> 2; else -> 3 } }",
        )
        .expect("source should register");
    let lexed = lex(&sources, source_id).expect("lex should succeed");
    let parsed = parse_block(&sources, &lexed).expect("parse_block should succeed");
    assert_eq!(parsed.diagnostics.len(), 1);
}
