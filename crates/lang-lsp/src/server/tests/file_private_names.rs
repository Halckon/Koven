//! SPEC-1338：同包不同文件的同名 `private` 声明在编辑器功能中保持各自身份。
use super::*;
use lsp_types::{
    Location,
    request::{References, Rename},
};

const SOURCE: &str = "package app\n\
private class Res(val tag: Int) { fun show(): Int = tag }\n\
private fun helper(own r: Res): Int = r.show()\n";

#[test]
fn definition_references_and_rename_stay_inside_the_declaring_file() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uris = ["a", "b"].map(|name| {
        format!("file:///workspace/app/{name}.ko")
            .parse::<lsp_types::Uri>()
            .expect("uri")
    });
    let text =
        ["first", "second"].map(|name| format!("{SOURCE}fun {name}(): Int = helper(Res(1))\n"));
    let text = [
        text[0].clone(),
        format!(
            "{}private fun hidden(a: Int): Int = 1\nprivate class Hidden\nclass Shown\n",
            text[1]
        ),
    ];
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "app/a.ko", "uri": uris[0], "text": text[0]},
                {"root": "src", "logicalPath": "app/b.ko", "uri": uris[1], "text": text[1]}
            ]
        }}})),
    );
    for publication in receive_publications(&client, 2) {
        assert!(publication.diagnostics.is_empty(), "{publication:?}");
    }

    let mut id = 10;
    for (uri, text) in uris.iter().zip(&text) {
        // (名称, 末次使用的序号, 含声明的出现次数)
        for (name, last, occurrences) in [("Res", 2, 3), ("helper", 1, 2), ("show", 1, 2)] {
            let position = position_of(text, name, last);
            assert_scalar_definition(
                &client,
                RequestId::from(id),
                uri,
                position,
                uri,
                text,
                name,
                0,
            );
            send_request(
                &client,
                RequestId::from(id + 1),
                References::METHOD,
                serde_json::json!({
                    "textDocument": {"uri": uri}, "position": position,
                    "context": {"includeDeclaration": true}
                }),
            );
            let locations: Vec<Location> = serde_json::from_value(
                receive_response(&client)
                    .response_result
                    .expect("references"),
            )
            .expect("locations");
            assert_eq!(locations.len(), occurrences, "{name}");
            assert!(locations.iter().all(|found| &found.uri == uri), "{name}");

            send_request(
                &client,
                RequestId::from(id + 2),
                Rename::METHOD,
                serde_json::json!({
                    "textDocument": {"uri": uri}, "position": position,
                    "newName": format!("{name}Renamed")
                }),
            );
            let edit: serde_json::Value =
                receive_response(&client).response_result.expect("rename");
            let changes = edit["changes"].as_object().expect("changes");
            assert_eq!(changes.len(), 1, "{name}: {changes:?}");
            let edits = &changes[uri.as_str()];
            assert_eq!(
                edits.as_array().expect("edits").len(),
                occurrences,
                "{name}"
            );
            id += 3;
        }
    }

    // 新名称只与另一文件的 `private` 同名时允许；与可见声明同名时仍拒绝。
    for (name, new_name, accepted) in [
        ("helper", "hidden", true),
        ("Res", "Hidden", true),
        ("Res", "Shown", false),
    ] {
        send_request(
            &client,
            RequestId::from(id),
            Rename::METHOD,
            serde_json::json!({
                "textDocument": {"uri": uris[0]},
                "position": position_of(&text[0], name, 0),
                "newName": new_name
            }),
        );
        let result = receive_response(&client).response_result;
        assert_eq!(
            result.is_ok_and(|edit| !edit.is_null()),
            accepted,
            "{new_name}"
        );
        id += 1;
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("server result");
}

/// 类型在当前文件不可见时，补分支只能给 `else`：写出它的名字会解析到本文件的同名声明。
#[test]
fn when_branches_never_spell_an_enum_hidden_in_another_file() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uris = ["a", "b"].map(|name| {
        format!("file:///workspace/app/{name}.ko")
            .parse::<lsp_types::Uri>()
            .expect("uri")
    });
    let text = [
        "package app\n\
         private enum class E { P, Q(n: Int) }\n\
         internal fun me(): E = E.P\n\
         internal fun mn(): E? = null\n\
         fun local(): Unit { val r = when (me()) { } }\n",
        "package app\n\
         private enum class E { X, Y }\n\
         fun plain(): Unit { val r = when (me()) { } }\n\
         fun nullable(): Unit { val r = when (mn()) { } }\n\
         fun local(own e: E): Unit { val r = when (e) { } }\n",
    ];
    let capabilities = serde_json::from_value(serde_json::json!({"textDocument": {
        "codeAction": {"codeActionLiteralSupport": {"codeActionKind": {"valueSet": ["quickfix"]}}}
    }}))
    .expect("capabilities");
    initialize_with_capabilities_and_options(
        &client,
        capabilities,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "app/a.ko", "uri": uris[0], "text": text[0]},
                {"root": "src", "logicalPath": "app/b.ko", "uri": uris[1], "text": text[1]}
            ]
        }}})),
    );
    // 源码只有 `when` 未穷尽这一类问题，动作结果不受其他错误影响。
    for publication in receive_publications(&client, 2) {
        for diagnostic in &publication.diagnostics {
            assert_eq!(
                diagnostic.code,
                Some(lsp_types::NumberOrString::String("L0111".to_owned())),
                "{publication:?}"
            );
        }
    }

    let mut id = 10;
    // (文件, 第几个 when, 应出现的模式；None 表示只许有 else)
    for (file, nth, own_case) in [
        (0, 0, Some("E.P ->")),
        (1, 0, None),
        (1, 1, None),
        (1, 2, Some("E.X ->")),
    ] {
        let position = position_of(text[file], "when", nth);
        send_request(
            &client,
            RequestId::from(id),
            "textDocument/codeAction",
            serde_json::json!({
                "textDocument": {"uri": uris[file]},
                "range": {"start": position, "end": position},
                "context": {"diagnostics": []}
            }),
        );
        id += 1;
        let actions = receive_response(&client)
            .response_result
            .expect("code actions");
        let branches = actions
            .as_array()
            .expect("actions")
            .iter()
            .filter(|action| {
                let title = action["title"].as_str().unwrap_or_default();
                title.contains("branch")
            })
            .map(|action| {
                action["edit"]["changes"][uris[file].as_str()][0]["newText"]
                    .as_str()
                    .expect("inserted text")
                    .trim()
                    .to_owned()
            })
            .collect::<Vec<_>>();
        assert!(!branches.is_empty(), "{file}/{nth}: {actions}");
        for inserted in &branches {
            match own_case {
                Some(case) => assert!(inserted.contains(case), "{file}/{nth}: {inserted}"),
                None => assert_eq!(inserted, "else -> error(\"TODO\")", "{file}/{nth}"),
            }
        }
    }

    // `is` 补全：每次只留一处未写完的条件，其余源码保持完整。
    for (version, body, visible) in [
        (1, "val r = me() is ", false),
        (2, "val r = when (me()) { is  }", false),
        (3, "val r = e is ", true),
        (4, "val r = when (e) { is  }", true),
    ] {
        let source = format!(
            "package app\nprivate enum class E {{ X, Y }}\nfun f(own e: E): Unit {{ {body} }}\n"
        );
        let (method, params) = if version == 1 {
            (
                DidOpenTextDocument::METHOD,
                serde_json::json!({"textDocument": {
                    "uri": uris[1], "languageId": "koven", "version": version, "text": source
                }}),
            )
        } else {
            (
                DidChangeTextDocument::METHOD,
                serde_json::json!({
                    "textDocument": {"uri": uris[1], "version": version},
                    "contentChanges": [{"text": source}]
                }),
            )
        };
        send_notification(&client, method, params);
        receive_publications(&client, 2);
        let mut position = position_of(&source, " is ", 0);
        position.character += 4;
        send_request(
            &client,
            RequestId::from(id),
            "textDocument/completion",
            serde_json::json!({"textDocument": {"uri": uris[1]}, "position": position}),
        );
        id += 1;
        let result = receive_response(&client)
            .response_result
            .expect("completion");
        let labels = result
            .as_array()
            .or_else(|| result["items"].as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item["label"].as_str())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for hidden in ["E.P", "E.Q"] {
            assert!(
                !labels.iter().any(|label| label.contains(hidden)),
                "{body}: {labels:?}"
            );
        }
        assert_eq!(labels.contains(&"E.X"), visible, "{body}: {labels:?}");
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("server result");
}
