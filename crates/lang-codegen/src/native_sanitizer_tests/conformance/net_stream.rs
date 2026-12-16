//! SPEC-0971：NET1 `TcpStream` 回环程序导出 ASan／LSan 输入（与 NET0 `net_listener` 同一导出器）。
//!
//! 程序取自 `lang-cli` 的 `net_stream`／`net_stream_io` 测试中不需要宿主对端的部分：握手与关闭、
//! 作用域结束释放、拒绝连接、借用监听器、提前返回与条件关闭、收发、半关闭、空数组、端点、
//! 对端关闭后写与关写后写。拒绝连接改为先 bind 再关闭得到空闲端口，输出不含随机端口；`BrokenPipe` 与对端关闭后写
//! 合为一个程序。
//! 需要宿主对端的 RST 与大块 `writeAll` 不在此列。
//! 程序文本在 `tests/fixtures/net_stream_programs.rs`，与 `lang-cli` 的 macOS `leaks` 检查共用。
use super::{ExportKind, PathBuf, TestDirectory, export_unit_ir, fs};

#[path = "../../../tests/fixtures/net_stream_programs.rs"]
mod net_stream_programs;
use net_stream_programs::{PRELUDE, PROGRAMS, SINGLE_ENTRY_ONLY};

#[test]
fn net_stream_programs_export_verified_sanitizer_ir() {
    let temporary = TestDirectory::create();
    let directory = std::env::var_os("KOVEN_SANITIZER_NET_STREAM_ARTIFACTS")
        .map_or_else(|| temporary.join("net-stream"), PathBuf::from);
    fs::create_dir(&directory).expect("net stream sanitizer export directory must be new");
    for (name, body, expected) in PROGRAMS {
        let source = format!("{PRELUDE}{body}");
        let project = format!("package app\n{source}");
        let modes = [
            ("single", "single", "main.ko", source.as_str()),
            ("project", "src", "app/main.ko", project.as_str()),
        ];
        // 条件关闭在 CLI 测试里只走单文件入口（prepared-resource 重试）；项目入口的资源准入另有
        // 条件，导出器不猜测，只导出与 CLI 测试相同的入口。
        let modes = if name == SINGLE_ENTRY_ONLY {
            &modes[..1]
        } else {
            &modes[..]
        };
        for &(mode, root, path, text) in modes {
            let label = format!("{name}-{mode}");
            let case = directory.join(&label);
            fs::create_dir(&case).unwrap();
            fs::write(case.join("main.ko"), text).unwrap();
            fs::write(case.join("expected.txt"), expected).unwrap();
            export_unit_ir(&case, &label, root, path, text, ExportKind::Net);
        }
    }
}
