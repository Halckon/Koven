//! SPEC-1034：NET3 公开超时重载（`timeout: koven.time.Duration`）的回环程序导出 ASan／LSan 输入（与
//! NET0～NET2 同一导出器）。
//!
//! 程序文本在 `tests/fixtures/net_timeout_programs.rs`，与 `lang-cli` 的端到端测试和 macOS `leaks` 检查
//! 共用；不需要宿主对端，两个入口都导出，输出不含随机端口。connect 超时依赖测试进程持有的 backlog
//! 填满的监听器，不在本程序集。
use super::{ExportKind, PathBuf, TestDirectory, export_unit_ir, fs};

#[path = "../../../tests/fixtures/net_timeout_programs.rs"]
mod net_timeout_programs;
use net_timeout_programs::{PRELUDE, PROGRAMS};

#[test]
fn net_timeout_programs_export_verified_sanitizer_ir() {
    let temporary = TestDirectory::create();
    let directory = std::env::var_os("KOVEN_SANITIZER_NET_TIMEOUT_ARTIFACTS")
        .map_or_else(|| temporary.join("net-timeout"), PathBuf::from);
    fs::create_dir(&directory).expect("net timeout sanitizer export directory must be new");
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
