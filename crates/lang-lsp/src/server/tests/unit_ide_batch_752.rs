use super::*;
use lsp_types::{
    Location, PrepareRenameResponse, ReferenceContext, ReferenceParams, RenameParams,
    TextDocumentPositionParams, WorkspaceEdit,
    request::{PrepareRenameRequest, References, Rename},
};

#[test]
fn synthetic_lambda_it_does_not_pollute_definition_references_or_prepare_rename() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch752_synthetic_it/main.ko"
        .parse()
        .expect("uri");

    let src = "\
fun apply(f: (Int) -> Int): Int = f(1)

fun run(): Int = apply({ it + it })
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // 1. Definition on `{` must NOT jump to `{`.
    let brace_pos = position_of(src, "{", 0);
    let brace_def = request_definition(&client, RequestId::from(1101_i32), &uri, brace_pos);
    assert!(
        brace_def.is_none(),
        "expected no definition on lambda opening brace `{{`, got {brace_def:?}"
    );

    // 2. References on `it` (with `include_declaration: true`) must NOT include `{`.
    let it_pos = position_of(src, "it", 0);
    send_request(
        &client,
        RequestId::from(1102_i32),
        References::METHOD,
        serde_json::to_value(ReferenceParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: it_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: ReferenceContext {
                include_declaration: true,
            },
        })
        .expect("refs"),
    );
    let refs: Option<Vec<Location>> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("refs resp");
    let refs = refs.unwrap_or_default();
    assert!(
        refs.iter().all(|loc| loc.range.start != brace_pos),
        "references on `it` must not include lambda `{{` brace, got {refs:?}"
    );
    assert_eq!(
        refs.len(),
        2,
        "expected exactly 2 `it` occurrences, got {refs:?}"
    );

    // 3. `prepareRename` on `{` must return `Ok(None)`, not `placeholder: "{"`.
    send_request(
        &client,
        RequestId::from(1103_i32),
        PrepareRenameRequest::METHOD,
        serde_json::to_value(TextDocumentPositionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            position: brace_pos,
        })
        .expect("prep brace"),
    );
    let prep_brace_resp = receive_response(&client);
    let prep_brace: Option<PrepareRenameResponse> =
        serde_json::from_value(prep_brace_resp.response_result.expect("ok")).expect("prep resp");
    assert!(
        prep_brace.is_none(),
        "expected prepareRename on `{{` to return None, got {prep_brace:?}"
    );

    // 4. `prepareRename` on `it` must return `Ok(None)` (not an `AliasReference` error).
    send_request(
        &client,
        RequestId::from(1104_i32),
        PrepareRenameRequest::METHOD,
        serde_json::to_value(TextDocumentPositionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            position: it_pos,
        })
        .expect("prep it"),
    );
    let prep_it_resp = receive_response(&client);
    let prep_it: Option<PrepareRenameResponse> = serde_json::from_value(
        prep_it_resp
            .response_result
            .expect("expected prepareRename on synthetic `it` to return Ok(None)"),
    )
    .expect("prep resp");
    assert!(
        prep_it.is_none(),
        "expected prepareRename on synthetic `it` to return None, got {prep_it:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn borrow_return_source_parameter_supports_definition_references_and_rename() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch753_borrow_from/main.ko".parse().expect("uri");

    let src = "\
class Boxed(public val value: Int)

fun peek(holder: Boxed): borrow Int from holder {
    return holder.value
}
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // 1. Definition on `holder` in `from holder` must jump to parameter `holder`.
    let from_holder_pos = position_of(src, "holder", 1);
    assert_scalar_definition(
        &client,
        RequestId::from(1105_i32),
        &uri,
        from_holder_pos,
        &uri,
        src,
        "holder",
        0,
    );

    // 2. Rename `holder` -> `boxRef` must update parameter, `from holder`, and `holder.value`.
    let param_pos = position_of(src, "holder", 0);
    send_request(
        &client,
        RequestId::from(1106_i32),
        Rename::METHOD,
        serde_json::to_value(RenameParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: param_pos,
            },
            new_name: "boxRef".to_owned(),
            work_done_progress_params: Default::default(),
        })
        .expect("rename"),
    );
    let rename_resp = receive_response(&client);
    let edit: Option<WorkspaceEdit> = serde_json::from_value(
        rename_resp
            .response_result
            .expect("expected rename of borrow-return source parameter to succeed"),
    )
    .expect("edit");
    #[allow(clippy::mutable_key_type)]
    let changes = edit.expect("workspace edit").changes.expect("changes");
    let doc_edits = changes.get(&uri).expect("doc edits");
    assert_eq!(
        doc_edits.len(),
        3,
        "expected 3 rename edits (param + `from holder` + `holder.value`), got {doc_edits:?}"
    );
    assert!(doc_edits.iter().any(|e| e.range.start == from_holder_pos));

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn rename_interface_method_and_override_coordinate_across_implementations() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch754_iface_rename/main.ko"
        .parse()
        .expect("uri");

    let src = "\
interface Greeter {
    fun greet(x: Int): Int
}

class Bot : Greeter {
    override fun greet(x: Int): Int = x
}

fun callBot(bot: Bot): Int = bot.greet(1)
fun <T: Greeter> callIface(g: T): Int = g.greet(2)
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // 1. Rename `Greeter.greet` -> `welcome` must update interface method, `Bot.override fun greet`, and both call sites.
    let iface_method_pos = position_of(src, "greet", 0);
    send_request(
        &client,
        RequestId::from(1107_i32),
        Rename::METHOD,
        serde_json::to_value(RenameParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: iface_method_pos,
            },
            new_name: "welcome".to_owned(),
            work_done_progress_params: Default::default(),
        })
        .expect("rename"),
    );
    let rename_resp = receive_response(&client);
    let edit: Option<WorkspaceEdit> = serde_json::from_value(
        rename_resp
            .response_result
            .expect("expected rename of interface method to succeed"),
    )
    .expect("edit");
    #[allow(clippy::mutable_key_type)]
    let changes = edit.expect("workspace edit").changes.expect("changes");
    let doc_edits = changes.get(&uri).expect("doc edits");
    assert_eq!(
        doc_edits.len(),
        4,
        "expected 4 rename edits (interface + override + 2 calls), got {doc_edits:?}"
    );

    // 2. Rename initiated from `Bot.override fun greet` must produce the exact same 4 coordinated edits.
    let override_method_pos = position_of(src, "greet", 1);
    send_request(
        &client,
        RequestId::from(1108_i32),
        Rename::METHOD,
        serde_json::to_value(RenameParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: override_method_pos,
            },
            new_name: "salute".to_owned(),
            work_done_progress_params: Default::default(),
        })
        .expect("rename override"),
    );
    let override_resp = receive_response(&client);
    let override_edit: Option<WorkspaceEdit> = serde_json::from_value(
        override_resp
            .response_result
            .expect("expected rename from override method to succeed"),
    )
    .expect("override edit");
    #[allow(clippy::mutable_key_type)]
    let override_changes = override_edit
        .expect("override workspace edit")
        .changes
        .expect("changes");
    let override_doc_edits = override_changes.get(&uri).expect("doc edits");
    assert_eq!(
        override_doc_edits.len(),
        4,
        "expected 4 rename edits from override method, got {override_doc_edits:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn references_on_interface_method_and_override_include_coordinated_implementations() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch755_iface_refs/main.ko".parse().expect("uri");

    let src = "\
interface Greeter {
    fun greet(x: Int): Int
}

class Bot : Greeter {
    override fun greet(x: Int): Int = x
}

fun callBot(bot: Bot): Int = bot.greet(1)
fun <T: Greeter> callIface(g: T): Int = g.greet(2)
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // 1. References on `Greeter.greet` with `include_declaration: true` must return all 4 sites.
    let iface_pos = position_of(src, "greet", 0);
    send_request(
        &client,
        RequestId::from(1109_i32),
        References::METHOD,
        serde_json::to_value(ReferenceParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: iface_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: ReferenceContext {
                include_declaration: true,
            },
        })
        .expect("refs"),
    );
    let all_refs: Option<Vec<Location>> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("refs resp");
    let all_refs = all_refs.unwrap_or_default();
    assert_eq!(
        all_refs.len(),
        4,
        "expected 4 coordinated references (interface + override + 2 calls), got {all_refs:?}"
    );

    // 2. References on `Bot.override fun greet` with `include_declaration: false` must return both call sites.
    let override_pos = position_of(src, "greet", 1);
    send_request(
        &client,
        RequestId::from(1110_i32),
        References::METHOD,
        serde_json::to_value(ReferenceParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: override_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: ReferenceContext {
                include_declaration: false,
            },
        })
        .expect("refs no decl"),
    );
    let call_refs: Option<Vec<Location>> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("refs resp");
    let call_refs = call_refs.unwrap_or_default();
    assert_eq!(
        call_refs.len(),
        2,
        "expected 2 call-site references (bot.greet + g.greet), got {call_refs:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn prepare_rename_rejects_builtin_display_override_and_call_site() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch756_builtin_override/main.ko"
        .parse()
        .expect("uri");

    let src = "\
public class Tag(val id: Int) : Display {
    public override fun toString(): String = \"tag\"
}

fun show(tag: Tag): String = tag.toString()
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // 1. `prepareRename` on `override fun toString` must return Ok(None) (implements builtin Display).
    let decl_pos = position_of(src, "toString", 0);
    send_request(
        &client,
        RequestId::from(1111_i32),
        PrepareRenameRequest::METHOD,
        serde_json::to_value(TextDocumentPositionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            position: decl_pos,
        })
        .expect("prep decl"),
    );
    let prep_decl: Option<PrepareRenameResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("prep resp");
    assert!(
        prep_decl.is_none(),
        "expected prepareRename on builtin Display override declaration to return None, got {prep_decl:?}"
    );

    // 2. `prepareRename` on `tag.toString()` must also return Ok(None).
    let call_pos = position_of(src, "toString", 1);
    send_request(
        &client,
        RequestId::from(1112_i32),
        PrepareRenameRequest::METHOD,
        serde_json::to_value(TextDocumentPositionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            position: call_pos,
        })
        .expect("prep call"),
    );
    let prep_call: Option<PrepareRenameResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("prep resp");
    assert!(
        prep_call.is_none(),
        "expected prepareRename on builtin Display override call site to return None, got {prep_call:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
