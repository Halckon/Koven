//! SPEC-1335 F1：重载因打开文档分析失败而未完成时，恢复后自动补上，不依赖客户端重发事件。

use super::spec1335_sync::{MAIN, MATH, Project, ask, at, codes, open, replace, start, stop};
use super::*;
use crate::analysis::INJECTED_FAILURE;
use std::collections::BTreeMap;

const EXTRA: &str = "package demo\npublic fun extra(): Int = 7\n";

fn watch(client: &Connection, changes: &[(String, i32)]) {
    let changes: Vec<_> = changes
        .iter()
        .map(|(uri, kind)| serde_json::json!({"uri": uri, "type": kind}))
        .collect();
    send_notification(
        client,
        "workspace/didChangeWatchedFiles",
        serde_json::json!({ "changes": changes }),
    );
}

/// 收到客户端当前应看到的诊断：同一 URI 以最后一次发布为准。
fn settled(client: &Connection) -> BTreeMap<String, Vec<String>> {
    // 随后的请求响应是屏障，此前的通知已全部处理。
    send_request(
        client,
        RequestId::from(77),
        "koven/barrier",
        serde_json::json!({}),
    );
    let mut latest = BTreeMap::new();
    loop {
        match client
            .receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("message")
        {
            Message::Response(response) if response.id == RequestId::from(77) => return latest,
            Message::Notification(item) if item.method == PublishDiagnostics::METHOD => {
                let params: PublishDiagnosticsParams =
                    serde_json::from_value(item.params).expect("diagnostics");
                let found = codes(&params).into_iter().map(|(code, _)| code).collect();
                latest.insert(params.uri.as_str().to_owned(), found);
            }
            _ => {}
        }
    }
}

struct Fixture {
    project: Project,
    main: String,
    math: String,
    extra: String,
    manifest: String,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let project = Project::new(label, "p");
        let root = format!("file://{}", project.dir.display());
        Self {
            main: format!("{root}/src/demo/main.ko"),
            math: format!("{root}/src/demo/math.ko"),
            extra: format!("{root}/src/demo/extra.ko"),
            manifest: format!("{root}/project.toml"),
            project,
        }
    }

    fn open_main(&self) -> (Connection, super::spec1335_sync::ServerThread) {
        let root = format!("file://{}", self.project.dir.display());
        let (client, handle) = start(Some(&root));
        open(&client, &self.main, 1, MAIN);
        settled(&client);
        (client, handle)
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.project.dir.join("src/demo").join(name), text).expect("write");
    }
}

#[test]
fn created_file_joins_once_the_out_of_sync_document_recovers() {
    let fixture = Fixture::new("reload-create");
    let (client, handle) = fixture.open_main();
    replace(&client, &fixture.main, 2, at(99, 0, 0), "x");
    fixture.write("extra.ko", EXTRA);
    watch(&client, &[(fixture.extra.clone(), 1)]);
    settled(&client);
    // 仍无法分析的编辑不会丢掉待重载。
    replace(&client, &fixture.main, 3, at(0, 0, 0), "x");
    settled(&client);
    let text = MAIN.replace("helper()", "extra()");
    replace(&client, &fixture.main, 4, None, &text);
    let latest = settled(&client);
    assert_eq!(latest.get(&fixture.main), Some(&Vec::new()));
    assert_eq!(latest.get(&fixture.extra), Some(&Vec::new()));
    stop(&client, handle);
}

#[test]
fn deleted_file_leaves_once_analysis_recovers() {
    let fixture = Fixture::new("reload-delete");
    let (client, handle) = fixture.open_main();
    let broken = format!("{MAIN}{INJECTED_FAILURE}\n");
    replace(&client, &fixture.main, 2, None, &broken);
    std::fs::remove_file(fixture.project.dir.join("src/demo/math.ko")).expect("remove");
    watch(&client, &[(fixture.math.clone(), 3)]);
    settled(&client);
    replace(&client, &fixture.main, 3, None, MAIN);
    let latest = settled(&client);
    assert_eq!(latest.get(&fixture.main), Some(&vec!["L0080".to_owned()]));
    stop(&client, handle);
}

/// 无法分析的磁盘文件不属于旧会话；它被修好时只有一个普通 CHANGED 事件。
#[test]
fn fixing_the_new_file_on_disk_completes_the_reload() {
    let fixture = Fixture::new("reload-disk");
    let (client, handle) = fixture.open_main();
    fixture.write("extra.ko", &format!("{EXTRA}{INJECTED_FAILURE}\n"));
    watch(&client, &[(fixture.extra.clone(), 1)]);
    settled(&client);
    fixture.write("extra.ko", EXTRA);
    watch(&client, &[(fixture.extra.clone(), 2)]);
    assert_eq!(settled(&client).get(&fixture.extra), Some(&Vec::new()));
    stop(&client, handle);
}

#[test]
fn manifest_change_and_batched_file_change_survive_a_failed_reload() {
    let fixture = Fixture::new("reload-manifest");
    let (client, handle) = fixture.open_main();
    let manifest = fixture.project.dir.join("project.toml");
    let valid = std::fs::read_to_string(&manifest).expect("manifest");
    let batch = [(fixture.manifest.clone(), 2), (fixture.math.clone(), 2)];

    // 打开文档失步：清单新增的源根与同批文件变更在恢复后一起生效。
    replace(&client, &fixture.main, 2, at(99, 0, 0), "x");
    let more = fixture.project.dir.join("more/demo");
    std::fs::create_dir_all(&more).expect("more");
    std::fs::write(more.join("extra.ko"), EXTRA).expect("extra");
    std::fs::write(&manifest, valid.replace("[\"src\"]", "[\"src\", \"more\"]")).expect("manifest");
    fixture.write("math.ko", &MATH.replace("helper", "renamed"));
    watch(&client, &batch);
    settled(&client);
    let text = MAIN.replace("helper()", "extra()\n    renamed()");
    replace(&client, &fixture.main, 3, None, &text);
    assert_eq!(settled(&client).get(&fixture.main), Some(&Vec::new()));

    // 清单本身无效时没有新配置，同批的文件变更仍须进入现有会话。
    std::fs::write(&manifest, "not a manifest").expect("manifest");
    fixture.write("math.ko", MATH);
    watch(&client, &batch);
    assert_eq!(
        settled(&client).get(&fixture.main),
        Some(&vec!["L0080".to_owned()])
    );
    stop(&client, handle);
}

/// 启动时已含分析内部失败的源码：服务仍须可用，修好后（无论经磁盘还是编辑器）自动恢复。
#[test]
fn startup_survives_a_source_that_fails_analysis() {
    for through_editor in [false, true] {
        let fixture = Fixture::new(&format!("reload-startup-{through_editor}"));
        fixture.write("math.ko", &format!("{MATH}{INJECTED_FAILURE}\n"));
        let root = format!("file://{}", fixture.project.dir.display());
        let (client, handle) = start(Some(&root));
        open(&client, &fixture.main, 1, MAIN);
        // 未完成分析时不得给出跨文件误报，也不得用占位快照作答。
        assert_eq!(settled(&client).get(&fixture.main), None);
        let position = Position::new(2, 6);
        assert_eq!(
            ask(&client, GotoDefinition::METHOD, &fixture.main, position),
            Err(lsp_server::ErrorCode::ContentModified as i32)
        );
        if through_editor {
            open(&client, &fixture.math, 1, MATH);
        } else {
            fixture.write("math.ko", MATH);
            watch(&client, &[(fixture.math.clone(), 2)]);
        }
        let latest = settled(&client);
        assert_eq!(latest.get(&fixture.main), Some(&Vec::new()));
        assert_eq!(latest.get(&fixture.math), Some(&Vec::new()));
        let target = ask(&client, GotoDefinition::METHOD, &fixture.main, position);
        assert_eq!(target.expect("definition")["uri"], fixture.math);
        stop(&client, handle);
    }
}

/// 失步期间的增量编辑不会触发无意义的完整磁盘重载（也不清除待重载标记），
/// 直到客户端以全文替换恢复同步后才执行重载。
#[test]
fn out_of_sync_edits_defer_pending_reload_until_full_replacement() {
    let fixture = Fixture::new("reload-defer-out-of-sync");
    let (client, handle) = fixture.open_main();
    let manifest = fixture.project.dir.join("project.toml");
    let valid = std::fs::read_to_string(&manifest).expect("manifest");

    // 制造失步并触发一次待补重载。
    replace(&client, &fixture.main, 2, at(99, 0, 0), "x");
    fixture.write("extra.ko", EXTRA);
    watch(&client, &[(fixture.extra.clone(), 1)]);
    settled(&client);

    // 失步期间暂时写坏 project.toml；若增量编辑错误地重试了 discover()，会命中 Discovery 错误并清掉 reload_pending。
    std::fs::write(&manifest, "not a manifest").expect("corrupt manifest");
    replace(&client, &fixture.main, 3, at(0, 0, 0), "x");
    settled(&client);

    // 恢复 manifest 并以全文替换结束失步，此时应补齐重载并纳入 extra.ko。
    std::fs::write(&manifest, valid).expect("restore manifest");
    let text = MAIN.replace("helper()", "extra()");
    replace(&client, &fixture.main, 4, None, &text);
    let latest = settled(&client);
    assert_eq!(latest.get(&fixture.main), Some(&Vec::new()));
    assert_eq!(latest.get(&fixture.extra), Some(&Vec::new()));
    stop(&client, handle);
}

/// 不属于新源集的 fallback 文档失步时，不应阻塞已恢复的项目重载。
#[test]
fn unrelated_out_of_sync_fallback_doc_does_not_block_reload() {
    let fixture = Fixture::new("reload-unrelated-fallback-out-of-sync");
    let (client, handle) = fixture.open_main();

    // 打开一个不属于项目源集的 fallback 文档并制造失步。
    let outside = fixture.project.dir.join("outside.ko");
    let outside_uri = format!("file://{}", outside.display());
    let outside_text = "fun outside(): Int = 1\n";
    open(&client, &outside_uri, 1, outside_text);
    replace(&client, &outside_uri, 2, at(99, 0, 0), "x");
    settled(&client);

    // 制造项目内的待补重载：项目文档失步期间新增 extra.ko 并触发 watch，再恢复项目文档（outside 仍保持失步）。
    replace(&client, &fixture.main, 2, at(99, 0, 0), "x");
    fixture.write("extra.ko", EXTRA);
    watch(&client, &[(fixture.extra.clone(), 1)]);
    settled(&client);

    let text = MAIN.replace("helper()", "extra()");
    replace(&client, &fixture.main, 3, None, &text);
    let latest = settled(&client);
    assert_eq!(latest.get(&fixture.main), Some(&Vec::new()));
    assert_eq!(latest.get(&fixture.extra), Some(&Vec::new()));
    stop(&client, handle);
}
