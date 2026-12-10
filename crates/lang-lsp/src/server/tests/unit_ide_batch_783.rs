//! SPEC-0392 §783+ 端到端 LSP 回归测试。

use super::*;
use lsp_types::{
    SemanticTokensParams, SemanticTokensResult, TextDocumentIdentifier,
    request::SemanticTokensFullRequest,
};

fn decode_semantic_tokens(tokens: &[lsp_types::SemanticToken]) -> Vec<(u32, u32, u32, u32, u32)> {
    let mut line = 0u32;
    let mut col = 0u32;
    let mut out = Vec::with_capacity(tokens.len());
    for tok in tokens {
        if tok.delta_line > 0 {
            line += tok.delta_line;
            col = tok.delta_start;
        } else {
            col += tok.delta_start;
        }
        out.push((
            line,
            col,
            tok.length,
            tok.token_type,
            tok.token_modifiers_bitset,
        ));
    }
    out
}

#[test]
fn semantic_tokens_marks_builtin_display_import_alias_as_declaration() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///workspace/app/display_alias.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "import koven.core.Display as D\n",
        "class Item : D {\n",
        "    public override fun toString(): String = \"item\"\n",
        "}\n",
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: source.to_owned(),
            },
        })
        .expect("didOpen"),
    );
    let _ = receive_diagnostics(&client);

    send_request(
        &client,
        RequestId::from(10_i32),
        SemanticTokensFullRequest::METHOD,
        serde_json::to_value(SemanticTokensParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("semanticTokens params"),
    );
    let response = receive_response(&client);
    let result: Option<SemanticTokensResult> =
        serde_json::from_value(response.response_result.expect("semanticTokens result"))
            .expect("typed semanticTokens");
    let SemanticTokensResult::Tokens(tokens) = result.expect("tokens") else {
        panic!("expected full tokens");
    };
    let decoded = decode_semantic_tokens(&tokens.data);

    let display_pos = position_of(source, "Display", 0);
    let alias_pos = position_of(source, "D", 1); // `D` after `as `

    let display_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == display_pos.line && c == display_pos.character)
        .copied()
        .expect("Display token");
    let alias_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == alias_pos.line && c == alias_pos.character)
        .copied()
        .expect("alias D token");

    const TT_INTERFACE: u32 = 2;
    const MOD_DECLARATION: u32 = 1 << 0;
    const MOD_DEFAULT_LIBRARY: u32 = 1 << 4;

    assert_eq!(display_tok.3, TT_INTERFACE);
    assert_ne!(display_tok.4 & MOD_DEFAULT_LIBRARY, 0);
    assert_eq!(display_tok.4 & MOD_DECLARATION, 0);

    assert_eq!(alias_tok.3, TT_INTERFACE);
    assert_ne!(
        alias_tok.4 & MOD_DEFAULT_LIBRARY,
        0,
        "alias D of Display should retain DEFAULT_LIBRARY"
    );
    assert_ne!(
        alias_tok.4 & MOD_DECLARATION,
        0,
        "alias D in `import Display as D` must carry DECLARATION modifier"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}
