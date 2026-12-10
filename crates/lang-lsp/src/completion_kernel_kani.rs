//! Kani 有界模型检验 harness：验证 `completion_kernel` 的 Snippet 决策、可见性门禁与种类映射。

use lang_frontend::name_resolution::{DeclarationVisibility, SymbolKind as FrontSymbolKind};
use lsp_types::CompletionItemKind;

use super::completion_kernel::{
    CompletionSnippetAction, classify_completion_snippet, declaration_rank_tag,
    map_completion_kind, member_accessible, top_level_accessible,
};

#[kani::proof]
fn verify_lsp_completion_snippet_decision_exhaustive() {
    let kind_tag: u8 = kani::any();
    let has_insert: bool = kani::any();
    let empty_params: bool = kani::any();
    let kind = match kind_tag % 5 {
        0 => None,
        1 => Some(CompletionItemKind::FUNCTION),
        2 => Some(CompletionItemKind::METHOD),
        3 => Some(CompletionItemKind::FIELD),
        _ => Some(CompletionItemKind::VARIABLE),
    };
    let action = classify_completion_snippet(kind, has_insert, empty_params);
    let callable = matches!(
        kind,
        Some(CompletionItemKind::FUNCTION | CompletionItemKind::METHOD)
    );
    if has_insert || !callable {
        assert_eq!(action, CompletionSnippetAction::KeepPlain);
    } else if empty_params {
        assert_eq!(action, CompletionSnippetAction::EmptyParens);
    } else {
        assert_eq!(action, CompletionSnippetAction::PlaceholderArg);
    }
}

#[kani::proof]
fn verify_lsp_completion_visibility_and_rank_exhaustive() {
    let inside: bool = kani::any();
    let vis_tag: u8 = kani::any();
    let vis = match vis_tag % 3 {
        0 => DeclarationVisibility::Public,
        1 => DeclarationVisibility::Internal,
        _ => DeclarationVisibility::Private,
    };
    assert_eq!(
        member_accessible(inside, vis),
        inside || vis != DeclarationVisibility::Private
    );
    assert_eq!(
        top_level_accessible(inside, vis),
        inside
            || matches!(
                vis,
                DeclarationVisibility::Public | DeclarationVisibility::Internal
            )
    );
    assert_eq!(declaration_rank_tag(true), "1");
    assert_eq!(declaration_rank_tag(false), "2");
}

#[kani::proof]
fn verify_lsp_completion_kind_projection_exhaustive() {
    let tag: u8 = kani::any();
    let front = match tag % 12 {
        0 => FrontSymbolKind::Function,
        1 => FrontSymbolKind::Constant,
        2 => FrontSymbolKind::Variable,
        3 => FrontSymbolKind::ValueParameter,
        4 => FrontSymbolKind::ForBinding,
        5 => FrontSymbolKind::LambdaParameter,
        6 => FrontSymbolKind::DestructuringBinding,
        7 => FrontSymbolKind::Field,
        8 => FrontSymbolKind::EnumVariant,
        9 => FrontSymbolKind::Classifier,
        10 => FrontSymbolKind::ObjectValue,
        _ => FrontSymbolKind::TypeParameter,
    };
    let lsp = map_completion_kind(front);
    match front {
        FrontSymbolKind::Function => assert_eq!(lsp, CompletionItemKind::FUNCTION),
        FrontSymbolKind::Constant => assert_eq!(lsp, CompletionItemKind::CONSTANT),
        FrontSymbolKind::Variable
        | FrontSymbolKind::ValueParameter
        | FrontSymbolKind::ForBinding
        | FrontSymbolKind::LambdaParameter
        | FrontSymbolKind::DestructuringBinding => assert_eq!(lsp, CompletionItemKind::VARIABLE),
        FrontSymbolKind::Field => assert_eq!(lsp, CompletionItemKind::FIELD),
        FrontSymbolKind::EnumVariant => assert_eq!(lsp, CompletionItemKind::ENUM_MEMBER),
        FrontSymbolKind::Classifier | FrontSymbolKind::ObjectValue => {
            assert_eq!(lsp, CompletionItemKind::CLASS)
        }
        FrontSymbolKind::TypeParameter => assert_eq!(lsp, CompletionItemKind::TYPE_PARAMETER),
        _ => assert_eq!(lsp, CompletionItemKind::TEXT),
    }
}
