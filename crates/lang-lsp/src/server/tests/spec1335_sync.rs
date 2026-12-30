//! SPEC-1335 F1/F8/F9：文本同步不受分析失败影响，越界列钳到行尾，未 shutdown 的 exit 报错。
//!
//! “分析失败”由 `analysis::INJECTED_FAILURE` 注释标记注入，不依赖某段真实源码恰好让前端内部失败。

use super::*;
use crate::{
    analysis::INJECTED_FAILURE,
    server::{ServerError, ServerOptions, run_with_options},
};
use lsp_types::Range;
use std::path::PathBuf;

pub(super) type ServerThread = thread::JoinHandle<Result<(), ServerError>>;

/// 磁盘上的最小两文件项目；`demo/main.ko` 调用 `demo/math.ko` 的 `helper`。
pub(super) struct Project {
    pub(super) dir: PathBuf,
}

pub(super) const MATH: &str = "package demo\npublic fun helper(): Int = 42\n";
pub(super) const MAIN: &str = "package demo\npublic fun main(): Unit {\n    helper()\n}\n";

impl Project {
    pub(super) fn new(label: &str, name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("koven-1335-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        // 除专门的符号链接用例外，都从规范路径出发。
        let dir = std::fs::canonicalize(base).expect("canonical").join(name);
        std::fs::create_dir_all(dir.join("src/demo")).expect("mkdir");
        std::fs::write(
            dir.join("project.toml"),
            "schema = \"koven.project\"\nversion = 1\n\n[project]\nname = \"demo\"\nsource-roots = [\"src\"]\n",
        )
        .expect("manifest");
        std::fs::write(dir.join("src/demo/math.ko"), MATH).expect("math");
        std::fs::write(dir.join("src/demo/main.ko"), MAIN).expect("main");
        Self { dir }
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.dir.parent().expect("base"));
    }
}

/// 以 `--workspace-manifest` 启动；`root` 是客户端拼写的项目根 URI。
pub(super) fn start(root: Option<&str>) -> (Connection, ServerThread) {
    let (server, client) = Connection::memory();
    let handle = thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            run_with_options(
                server,
                ServerOptions {
                    workspace_manifest: true,
                    diagnostic_context: false,
                },
            )
        })
        .expect("spawn");
    send_request(
        &client,
        RequestId::from(1),
        Initialize::METHOD,
        serde_json::json!({"capabilities": {}, "rootUri": root}),
    );
    receive_response(&client)
        .response_result
        .expect("initialize");
    send_notification(&client, Initialized::METHOD, serde_json::json!({}));
    (client, handle)
}

pub(super) fn stop(client: &Connection, handle: ServerThread) {
    shutdown(client);
    handle.join().expect("thread").expect("clean exit");
}

pub(super) fn open(client: &Connection, uri: &str, version: i32, text: &str) {
    send_notification(
        client,
        DidOpenTextDocument::METHOD,
        serde_json::json!({"textDocument": {
            "uri": uri, "languageId": "koven", "version": version, "text": text
        }}),
    );
}

fn close(client: &Connection, uri: &str) {
    send_notification(
        client,
        DidCloseTextDocument::METHOD,
        serde_json::json!({"textDocument": {"uri": uri}}),
    );
}

pub(super) fn replace(
    client: &Connection,
    uri: &str,
    version: i32,
    range: Option<Range>,
    text: &str,
) {
    let mut change = serde_json::json!({"text": text});
    if let Some(range) = range {
        change["range"] = serde_json::to_value(range).expect("range");
    }
    send_notification(
        client,
        DidChangeTextDocument::METHOD,
        serde_json::json!({
            "textDocument": {"uri": uri, "version": version},
            "contentChanges": [change]
        }),
    );
}

pub(super) fn at(line: u32, start: u32, end: u32) -> Option<Range> {
    Some(Range::new(
        Position::new(line, start),
        Position::new(line, end),
    ))
}

/// 发送带文档位置的请求；`Err` 是协议错误码。
pub(super) fn ask(
    client: &Connection,
    method: &'static str,
    uri: &str,
    position: Position,
) -> Result<serde_json::Value, i32> {
    send_request(
        client,
        RequestId::from(50),
        method,
        serde_json::json!({"textDocument": {"uri": uri}, "position": position}),
    );
    receive_response(client)
        .response_result
        .map_err(|error| error.code)
}

pub(super) fn codes(params: &PublishDiagnosticsParams) -> Vec<(String, Position)> {
    params
        .diagnostics
        .iter()
        .map(|item| {
            let Some(lsp_types::NumberOrString::String(code)) = &item.code else {
                panic!("diagnostic code")
            };
            (code.clone(), item.range.start)
        })
        .collect()
}

/// 收取一轮源集发布，返回指定文档那份。
fn published(client: &Connection, uri: &str) -> PublishDiagnosticsParams {
    receive_publications(client, 2)
        .into_iter()
        .find(|item| item.uri.as_str() == uri)
        .expect("publication")
}

const STALE: Result<serde_json::Value, i32> = Err(ErrorCode::ContentModified as i32);

#[test]
fn failed_analysis_in_source_set_does_not_drop_the_edit() {
    let project = Project::new("set", "p");
    let root = format!("file://{}", project.dir.display());
    let (main, math) = (
        format!("{root}/src/demo/main.ko"),
        format!("{root}/src/demo/math.ko"),
    );
    let (client, handle) = start(Some(&root));
    receive_publications(&client, 2);
    open(&client, &main, 1, MAIN);
    assert_eq!(codes(&published(&client, &main)), []);

    // 第 2 版分析失败：文本必须前进，旧快照不得按新文本的位置作答。
    let marker_width = INJECTED_FAILURE.encode_utf16().count() as u32;
    replace(&client, &main, 2, at(0, 12, 12), INJECTED_FAILURE);
    receive_log(&client);
    let call = Position::new(2, 6);
    for method in ["textDocument/hover", "textDocument/documentSymbol"] {
        assert_eq!(ask(&client, method, &main, call), STALE, "{method}");
    }
    // 未受影响的文件仍可做单文件查询；可能跨到过期文件的查询一律拒绝。
    let helper = Position::new(1, 13);
    assert!(ask(&client, "textDocument/hover", &math, helper).is_ok_and(|hover| !hover.is_null()));
    assert_eq!(
        ask(&client, "textDocument/definition", &math, helper),
        STALE
    );
    assert_eq!(ask(&client, "workspace/symbol", &math, helper), STALE);

    // 第 3 版只在客户端文本上才是“删掉标记”；旧实现在此误删换行后的内容。
    replace(&client, &main, 3, at(0, 12, 12 + marker_width), "");
    let recovered = published(&client, &main);
    assert_eq!((recovered.version, codes(&recovered)), (Some(3), vec![]));
    replace(&client, &main, 4, at(2, 4, 10), "absent");
    let expected = vec![("L0080".to_owned(), Position::new(2, 4))];
    assert_eq!(codes(&published(&client, &main)), expected);

    // 与重新打开全文一致。
    close(&client, &main);
    assert_eq!(codes(&published(&client, &main)), []);
    open(&client, &main, 1, &MAIN.replace("helper", "absent"));
    assert_eq!(codes(&published(&client, &main)), expected);
    stop(&client, handle);
}

#[test]
fn failed_analysis_outside_source_set_does_not_drop_the_edit() {
    let (client, handle) = start(None);
    let uri = "file:///spec1335/solo.ko";
    // 首次打开就失败的文档也必须进入会话，否则之后的编辑全部被当成未打开而忽略。
    open(
        &client,
        uri,
        1,
        &format!("{INJECTED_FAILURE}\nfun a(): Unit {{}}\n"),
    );
    receive_log(&client);
    assert_eq!(
        ask(&client, "textDocument/hover", uri, Position::new(1, 4)),
        STALE
    );
    let whole_line = Range::new(Position::new(0, 0), Position::new(1, 0));
    replace(&client, uri, 2, Some(whole_line), "");
    let recovered = receive_diagnostics(&client);
    assert_eq!((recovered.version, codes(&recovered)), (Some(2), vec![]));

    replace(&client, uri, 3, at(0, 0, 0), INJECTED_FAILURE);
    receive_log(&client);
    assert_eq!(
        ask(&client, "textDocument/hover", uri, Position::new(0, 4)),
        STALE
    );
    let marker_width = INJECTED_FAILURE.encode_utf16().count() as u32;
    replace(&client, uri, 4, at(0, 0, marker_width), "");
    assert_eq!(codes(&receive_diagnostics(&client)), []);
    replace(&client, uri, 5, at(0, 15, 15), " absent ");
    assert_eq!(
        codes(&receive_diagnostics(&client)),
        [("L0080".to_owned(), Position::new(0, 16))]
    );
    stop(&client, handle);
}

#[test]
fn closing_during_failed_analysis_releases_the_overlay() {
    let project = Project::new("close", "p");
    let root = format!("file://{}", project.dir.display());
    let (main, math) = (
        format!("{root}/src/demo/main.ko"),
        format!("{root}/src/demo/math.ko"),
    );
    let (client, handle) = start(Some(&root));
    receive_publications(&client, 2);
    open(&client, &main, 1, MAIN);
    receive_publications(&client, 2);
    open(&client, &math, 1, INJECTED_FAILURE);
    receive_log(&client);
    // main 关闭时 math 仍使分析失败；关闭必须生效，重新打开不得被当成重复打开。
    close(&client, &main);
    receive_log(&client);
    open(&client, &main, 1, &MAIN.replace("helper", "absent"));
    receive_log(&client);
    replace(&client, &math, 2, None, MATH);
    assert_eq!(
        codes(&published(&client, &main)),
        [("L0080".to_owned(), Position::new(2, 4))]
    );
    stop(&client, handle);
}

#[test]
fn unappliable_change_stays_out_of_sync_until_full_text() {
    let (client, handle) = start(None);
    let uri = "file:///spec1335/split.ko";
    open(&client, uri, 1, "// 😀\nfun a(): Unit {}\n");
    receive_diagnostics(&client);
    // 三种都无法得到客户端的真实文本：代理对中间、不存在的行、起止颠倒。
    for (version, range) in [
        (2, at(0, 4, 4)),
        (4, at(99, 0, 0)),
        (
            6,
            Some(Range::new(Position::new(1, 4), Position::new(1, 0))),
        ),
    ] {
        replace(&client, uri, version, range, "x");
        receive_log(&client);
        // 后续增量以未知文本为基准，不能拿旧文本拼出一个看似成功的结果。
        replace(&client, uri, version + 1, at(1, 4, 5), "b");
        receive_log(&client);
        assert_eq!(
            ask(&client, "textDocument/hover", uri, Position::new(1, 4)),
            STALE
        );
    }
    replace(&client, uri, 8, None, "fun b(): Unit {}\n");
    assert_eq!(receive_diagnostics(&client).version, Some(8));
    assert!(ask(&client, "textDocument/hover", uri, Position::new(0, 4)).is_ok());
    stop(&client, handle);
}

#[test]
fn change_character_past_line_end_defaults_to_line_end() {
    let (client, handle) = start(None);
    let uri = "file:///spec1335/clamp.ko";
    for (index, newline) in ["\n", "\r\n"].into_iter().enumerate() {
        let version = 10 * index as i32;
        let text = format!("fun a(): Unit {{}}{newline}// 😀 tail{newline}");
        open(&client, uri, version, &text);
        receive_diagnostics(&client);
        // 起点在行内、终点超出行尾：只替换到行尾，不得吞掉换行符。
        replace(&client, uri, version + 1, at(0, 14, 999), "{ absent }// ok");
        assert_eq!(
            codes(&receive_diagnostics(&client)),
            [("L0080".to_owned(), Position::new(0, 16))],
            "{newline:?}"
        );
        // 起止都超出行尾等于在行尾插入。
        replace(
            &client,
            uri,
            version + 2,
            at(1, 999, 1000),
            "\nfun b(): Unit { gone }",
        );
        assert_eq!(
            codes(&receive_diagnostics(&client)),
            [
                ("L0080".to_owned(), Position::new(0, 16)),
                ("L0080".to_owned(), Position::new(2, 16))
            ],
            "{newline:?}"
        );
        close(&client, uri);
        receive_diagnostics(&client);
    }
    stop(&client, handle);
}

/// 裸 CR 也是 LSP 行尾；它在 Koven 中另有词法诊断，因此直接核对文本。
#[test]
fn change_character_clamp_keeps_a_standalone_cr() {
    let change = TextDocumentContentChangeEvent {
        range: at(0, 1, 999),
        range_length: None,
        text: "X".to_owned(),
    };
    assert_eq!(
        crate::position_adapter::apply_content_changes("a😀\rb", &[change]).expect("clamped"),
        "aX\rb"
    );
}

#[test]
fn exit_without_shutdown_is_an_error() {
    let (client, handle) = start(None);
    send_notification(&client, Exit::METHOD, serde_json::Value::Null);
    // `main` 把错误返回映射为退出码 1；shutdown 后的 exit 由 `stop` 覆盖。
    drop(client.sender);
    let result = handle.join().expect("thread");
    assert!(result.is_err(), "exit without shutdown must fail");
}
