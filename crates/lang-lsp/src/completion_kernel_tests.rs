use lang_frontend::name_resolution::{DeclarationVisibility, SymbolKind as FrontSymbolKind};
use lsp_types::CompletionItemKind;

use super::completion_kernel::{
    CompletionSnippetAction, classify_completion_snippet, declaration_rank_tag,
    map_completion_kind, member_accessible, top_level_accessible,
};

#[test]
fn completion_snippet_and_visibility_match_rules() {
    assert_eq!(
        classify_completion_snippet(Some(CompletionItemKind::FUNCTION), false, true),
        CompletionSnippetAction::EmptyParens
    );
    assert_eq!(
        classify_completion_snippet(Some(CompletionItemKind::METHOD), false, false),
        CompletionSnippetAction::PlaceholderArg
    );
    assert_eq!(
        classify_completion_snippet(Some(CompletionItemKind::METHOD), true, false),
        CompletionSnippetAction::KeepPlain
    );
    assert_eq!(
        classify_completion_snippet(Some(CompletionItemKind::FIELD), false, true),
        CompletionSnippetAction::KeepPlain
    );

    assert!(member_accessible(true, DeclarationVisibility::Private));
    assert!(!member_accessible(false, DeclarationVisibility::Private));
    assert!(top_level_accessible(false, DeclarationVisibility::Internal));
    assert_eq!(declaration_rank_tag(true), "1");
    assert_eq!(declaration_rank_tag(false), "2");
    assert_eq!(
        map_completion_kind(FrontSymbolKind::LambdaParameter),
        CompletionItemKind::VARIABLE
    );
    assert_eq!(
        map_completion_kind(FrontSymbolKind::DestructuringBinding),
        CompletionItemKind::VARIABLE
    );
    assert_eq!(
        map_completion_kind(FrontSymbolKind::ObjectValue),
        CompletionItemKind::CLASS
    );
}
