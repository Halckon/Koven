//! SPEC-1335 F5：同一磁盘文件的不同 URI 拼写属于同一源集，对外只使用客户端的拼写。

use super::spec1335_sync::{MAIN, MATH, Project, ask, open, start, stop};
use super::*;
use lsp_types::{NumberOrString, request::HoverRequest};

/// 打开 main 后零诊断，且跨文件定义以客户端根 URI 的拼写返回。
fn assert_project_opens_under(root: &str) {
    let (client, handle) = start(Some(root));
    let uris: Vec<_> = receive_publications(&client, 2)
        .iter()
        .map(|item| item.uri.as_str().to_owned())
        .collect();
    let (main, math) = (
        format!("{root}/src/demo/main.ko"),
        format!("{root}/src/demo/math.ko"),
    );
    assert_eq!(uris, [main.clone(), math.clone()]);
    open(&client, &main, 1, MAIN);
    for item in receive_publications(&client, 2) {
        assert!(item.diagnostics.is_empty(), "{root}: {item:?}");
    }
    let target =
        ask(&client, GotoDefinition::METHOD, &main, Position::new(2, 6)).expect("definition");
    assert_eq!(target["uri"], serde_json::json!(math), "{root}");
    stop(&client, handle);
}

#[test]
fn unescaped_legal_uri_characters_match_the_source_set() {
    let project = Project::new("chars", "a+b@c(1)',;=&!$*:");
    assert_project_opens_under(&format!("file://{}", project.dir.display()));
}

#[cfg(unix)]
#[test]
fn symlinked_project_root_matches_the_source_set() {
    let project = Project::new("link", "real");
    let link = project.dir.with_file_name("link");
    std::os::unix::fs::symlink(&project.dir, &link).expect("symlink");
    assert_project_opens_under(&format!("file://{}", link.display()));
}

#[cfg(unix)]
#[test]
fn symlinked_source_root_keeps_client_spelling() {
    let project = Project::new("src-link", "real");
    let real_src = project.dir.join("real_src");
    let src_link = project.dir.join("src");
    std::fs::rename(&src_link, &real_src).expect("rename src");
    std::os::unix::fs::symlink(&real_src, &src_link).expect("symlink src");
    assert_project_opens_under(&format!("file://{}", project.dir.display()));
}

#[test]
fn opened_spelling_replaces_the_discovered_one() {
    let project = Project::new("adopt", "p");
    let root = format!("file://{}", project.dir.display());
    let (discovered, opened) = (
        format!("{root}/src/demo/math.ko"),
        format!("{root}/src/demo/m%61th.ko"),
    );
    let main = format!("{root}/src/demo/main.ko");
    let (client, handle) = start(Some(&root));
    receive_publications(&client, 2);

    // 旧拼写上的诊断先清空，再以客户端拼写发布，避免同一文件出现两份问题。
    open(&client, &opened, 7, MATH);
    let cleared = receive_diagnostics(&client);
    assert_eq!(cleared.uri.as_str(), discovered);
    assert!(cleared.diagnostics.is_empty());
    let published = receive_publications(&client, 2);
    assert_eq!(published[1].uri.as_str(), opened);
    assert_eq!(published[1].version, Some(7));
    assert!(published.iter().all(|item| item.diagnostics.is_empty()));

    // 同一文件以另一拼写再次打开是独立文本，不得写入第一份 overlay。
    open(&client, &discovered, 1, "fun other(): Unit { absent }\n");
    assert_eq!(receive_diagnostics(&client).uri.as_str(), discovered);

    open(&client, &main, 1, MAIN);
    assert!(
        receive_publications(&client, 2)
            .iter()
            .all(|item| item.diagnostics.is_empty())
    );
    let target =
        ask(&client, GotoDefinition::METHOD, &main, Position::new(2, 6)).expect("definition");
    assert_eq!(target["uri"], serde_json::json!(opened));

    // 重新发现后仍沿用打开的拼写，未保存文本与版本不丢。
    send_notification(
        &client,
        "workspace/didChangeWatchedFiles",
        serde_json::json!({"changes": [{"uri": format!("{root}/project.toml"), "type": 2}]}),
    );
    let reloaded = receive_publications(&client, 2);
    assert_eq!(reloaded[1].uri.as_str(), opened);
    assert_eq!(reloaded[1].version, Some(7));
    stop(&client, handle);
}

#[test]
fn watched_change_with_another_spelling_refreshes_the_closed_file() {
    let project = Project::new("watch", "p");
    let root = format!("file://{}", project.dir.display());
    let (client, handle) = start(Some(&root));
    receive_publications(&client, 2);
    std::fs::write(
        project.dir.join("src/demo/math.ko"),
        MATH.replace("helper", "renamed"),
    )
    .expect("edit");
    send_notification(
        &client,
        "workspace/didChangeWatchedFiles",
        serde_json::json!({"changes": [{"uri": format!("{root}/src/demo/m%61th.ko"), "type": 2}]}),
    );
    let published = receive_publications(&client, 2);
    assert_eq!(published[0].diagnostics.len(), 1, "{published:?}");
    stop(&client, handle);
}

#[cfg(unix)]
#[test]
fn watched_change_reads_event_path_after_client_symlink_is_removed() {
    let project = Project::new("watch_symlink", "p");
    let root = format!("file://{}", project.dir.display());
    let link_path = project.dir.with_file_name("math-link.ko");
    std::os::unix::fs::symlink(project.dir.join("src/demo/math.ko"), &link_path).expect("symlink");
    let link_uri = format!("file://{}", link_path.display());

    let (client, handle) = start(Some(&root));
    receive_publications(&client, 2);

    open(&client, &link_uri, 1, MATH);
    receive_diagnostics(&client);
    receive_publications(&client, 2);

    send_notification(
        &client,
        "textDocument/didClose",
        serde_json::json!({"textDocument": {"uri": link_uri}}),
    );
    let cleared = receive_diagnostics(&client);
    assert_eq!(cleared.uri.as_str(), link_uri);
    assert!(cleared.diagnostics.is_empty());
    receive_publications(&client, 2);

    std::fs::remove_file(&link_path).expect("remove symlink");
    std::fs::write(
        project.dir.join("src/demo/math.ko"),
        MATH.replace("helper", "renamed"),
    )
    .expect("edit");

    send_notification(
        &client,
        "workspace/didChangeWatchedFiles",
        serde_json::json!({"changes": [{"uri": format!("{root}/src/demo/math.ko"), "type": 2}]}),
    );
    let published = receive_publications(&client, 2);
    assert_eq!(published[0].diagnostics.len(), 1, "{published:?}");
    stop(&client, handle);
}

#[cfg(unix)]
#[test]
fn retargeted_symlink_after_close_does_not_pollute_original_source() {
    let project = Project::new("retarget_symlink", "p");
    let root = format!("file://{}", project.dir.display());
    let link_path = project.dir.with_file_name("retarget-link.ko");
    let other_path = project.dir.with_file_name("other.ko");
    std::fs::write(&other_path, "fun unrelated(): Unit { absent }\n").expect("write other");
    std::os::unix::fs::symlink(project.dir.join("src/demo/math.ko"), &link_path).expect("symlink");
    let link_uri = format!("file://{}", link_path.display());
    let main_uri = format!("{root}/src/demo/main.ko");
    let math_uri = format!("{root}/src/demo/math.ko");

    let (client, handle) = start(Some(&root));
    receive_publications(&client, 2);

    open(&client, &link_uri, 1, MATH);
    receive_diagnostics(&client);
    receive_publications(&client, 2);

    send_notification(
        &client,
        "textDocument/didClose",
        serde_json::json!({"textDocument": {"uri": link_uri}}),
    );
    let cleared = receive_diagnostics(&client);
    assert_eq!(cleared.uri.as_str(), link_uri);
    assert!(cleared.diagnostics.is_empty());
    let restored = receive_publications(&client, 2);
    assert_eq!(restored[1].uri.as_str(), math_uri);
    assert!(restored.iter().all(|item| item.diagnostics.is_empty()));

    // 将符号链接改指向工作区外的其他文件后，监控事件与重新打开均不得污染原 math.ko。
    std::fs::remove_file(&link_path).expect("remove old symlink");
    std::os::unix::fs::symlink(&other_path, &link_path).expect("retarget symlink");

    send_notification(
        &client,
        "workspace/didChangeWatchedFiles",
        serde_json::json!({"changes": [{"uri": link_uri, "type": 2}]}),
    );

    open(&client, &link_uri, 2, "fun unrelated(): Unit { absent }\n");
    let single_doc = receive_diagnostics(&client);
    assert_eq!(single_doc.uri.as_str(), link_uri);
    assert_eq!(single_doc.diagnostics.len(), 1);

    open(&client, &main_uri, 1, MAIN);
    let published = receive_publications(&client, 2);
    assert!(
        published.iter().all(|item| item.diagnostics.is_empty()),
        "retargeted symlink polluted math.ko: {published:?}"
    );
    let target = ask(
        &client,
        GotoDefinition::METHOD,
        &main_uri,
        Position::new(2, 6),
    )
    .expect("definition");
    assert_eq!(target["uri"], serde_json::json!(math_uri));
    stop(&client, handle);
}

#[test]
fn same_package_private_interface_l0093_and_hover_distinguish_files() {
    let project = Project::new("private_iface", "p");
    let a_src = "package demo\n\
                 private interface Tag\n\
                 fun <T : Tag> useTag(x: T): Unit {}\n";
    let b_src = "package demo\n\
                 private interface Tag\n\
                 class B : Tag\n\
                 fun f(b: B): Unit {\n\
                     useTag(b)\n\
                 }\n";
    std::fs::write(project.dir.join("src/demo/main.ko"), a_src).expect("write a");
    std::fs::write(project.dir.join("src/demo/math.ko"), b_src).expect("write b");

    let root = format!("file://{}", project.dir.display());
    let a_uri = format!("{root}/src/demo/main.ko");
    let b_uri = format!("{root}/src/demo/math.ko");
    let (client, handle) = start(Some(&root));
    let published = receive_publications(&client, 2);

    // 1. L0093 in math.ko must distinguish demo/main.ko's private interface Tag.
    let b_diags = published
        .iter()
        .find(|p| p.uri.as_str() == b_uri)
        .expect("math.ko diagnostics");
    let l0093 = b_diags
        .diagnostics
        .iter()
        .find(|d| d.code == Some(NumberOrString::String("L0093".to_owned())))
        .expect("expected L0093 diagnostic");
    assert!(
        l0093.message.contains("demo.Tag (demo/main.ko)"),
        "expected L0093 to distinguish file, got: {}",
        l0093.message
    );

    // 2. Hover on `Tag` in main.ko vs math.ko must distinguish their files.
    let hover_a =
        ask(&client, HoverRequest::METHOD, &a_uri, Position::new(1, 19)).expect("hover Tag a");
    let hover_b =
        ask(&client, HoverRequest::METHOD, &b_uri, Position::new(1, 19)).expect("hover Tag b");
    let hover_a_text = hover_a["contents"]["value"].as_str().unwrap_or("");
    let hover_b_text = hover_b["contents"]["value"].as_str().unwrap_or("");
    assert!(
        hover_a_text.contains("`package demo` (`demo/main.ko`)"),
        "expected main.ko Tag hover to include file: {hover_a_text}"
    );
    assert!(
        hover_b_text.contains("`package demo` (`demo/math.ko`)"),
        "expected math.ko Tag hover to include file: {hover_b_text}"
    );

    // 3. Hover on type parameter `T` in main.ko must distinguish `Tag (demo/main.ko)`.
    let hover_tp =
        ask(&client, HoverRequest::METHOD, &a_uri, Position::new(2, 5)).expect("hover T");
    let hover_tp_text = hover_tp["contents"]["value"].as_str().unwrap_or("");
    assert!(
        hover_tp_text.contains("Tag (demo/main.ko)"),
        "expected type param hover to distinguish Tag file: {hover_tp_text}"
    );

    // 4. Hover on `useTag` in math.ko must show its origin file `demo/main.ko`.
    let hover_call =
        ask(&client, HoverRequest::METHOD, &b_uri, Position::new(4, 6)).expect("hover useTag");
    let hover_call_text = hover_call["contents"]["value"].as_str().unwrap_or("");
    assert!(
        hover_call_text.contains("`package demo` (`demo/main.ko`)"),
        "expected useTag hover to include origin file: {hover_call_text}"
    );

    stop(&client, handle);
}
