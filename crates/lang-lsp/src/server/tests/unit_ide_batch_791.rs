//! SPEC-0392 §791+ 端到端 LSP 回归测试。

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
fn semantic_tokens_marks_object_const_val_as_static_and_readonly() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///workspace/app/object_const.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "public object Config {\n",
        "    public const val MAX_RETRIES: Int = 3\n",
        "}\n",
        "fun demo(): Int = Config.MAX_RETRIES\n",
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

    let decl_pos = position_of(source, "MAX_RETRIES", 0);
    let ref_pos = position_of(source, "MAX_RETRIES", 1);

    let decl_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == decl_pos.line && c == decl_pos.character)
        .copied()
        .expect("MAX_RETRIES declaration token");
    let ref_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == ref_pos.line && c == ref_pos.character)
        .copied()
        .expect("MAX_RETRIES reference token");

    const TT_VARIABLE: u32 = 10;
    const MOD_DECLARATION: u32 = 1 << 0;
    const MOD_READONLY: u32 = 1 << 1;
    const MOD_STATIC: u32 = 1 << 3;

    assert_eq!(decl_tok.3, TT_VARIABLE);
    assert_ne!(decl_tok.4 & MOD_DECLARATION, 0);
    assert_ne!(decl_tok.4 & MOD_READONLY, 0);
    assert_ne!(
        decl_tok.4 & MOD_STATIC,
        0,
        "singleton object `const val` declaration must carry STATIC modifier"
    );

    assert_eq!(ref_tok.3, TT_VARIABLE);
    assert_eq!(ref_tok.4 & MOD_DECLARATION, 0);
    assert_ne!(ref_tok.4 & MOD_READONLY, 0);
    assert_ne!(
        ref_tok.4 & MOD_STATIC,
        0,
        "singleton object `const val` reference must carry STATIC modifier"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}
