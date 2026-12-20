//! SPEC-0927：NET0 `TcpListener` 程序集导出 ASan／LSan 输入（与 NET1–NET3 同一导出器）。
//!
//! 程序文本在 `tests/fixtures/net_listener_programs.rs`（4 个程序：bind／localAddr／close 与作用域结束、
//! bind 失败经 `?` 传播、显式 close 后重绑、条件关闭），与 `lang-cli` 的 macOS `leaks` 检查和端到端测试
//! 共用。两个入口都导出；输出不含随机端口。单程序的 `conformance::net_listener_program_exports_verified_sanitizer_ir`
//! 保留不变。
use super::{ExportKind, PathBuf, TestDirectory, export_unit_ir, fs};

#[path = "../../../tests/fixtures/net_listener_programs.rs"]
mod net_listener_programs;
use net_listener_programs::{PRELUDE, PROGRAMS};

#[test]
fn net_listener_programs_export_verified_sanitizer_ir() {
    let temporary = TestDirectory::create();
    let directory = std::env::var_os("KOVEN_SANITIZER_NET_LISTENER_ARTIFACTS")
        .map_or_else(|| temporary.join("net-listener"), PathBuf::from);
    fs::create_dir(&directory).expect("net listener sanitizer export directory must be new");
    for (name, body, expected) in PROGRAMS {
        let source = format!("{PRELUDE}{body}");
        let project = format!("package app\n{source}");
        for (mode, root, path, text) in [
            ("single", "single", "main.ko", source.as_str()),
            ("project", "src", "app/main.ko", project.as_str()),
        ] {
            let label = format!("{name}-{mode}");
            let case = directory.join(&label);
            fs::create_dir(&case).unwrap();
            fs::write(case.join("main.ko"), text).unwrap();
            fs::write(case.join("expected.txt"), expected).unwrap();
            export_unit_ir(&case, &label, root, path, text, ExportKind::Net);
        }
    }
}
