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
