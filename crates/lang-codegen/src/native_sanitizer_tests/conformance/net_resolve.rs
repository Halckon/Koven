//! SPEC-1032：NET3 主机名解析程序导出 ASan／LSan 输入（与 NET0–NET2 同一导出器）。
//!
//! 程序只依赖数字字符串、`localhost` 与 `.invalid` 名字的失败（见夹具说明），覆盖宿主成功后
//! `freeaddrinfo`、宿主失败、标准库校验拒绝与 connectHost。两个入口都导出；输出不含随机端口。
//! 程序文本在 `tests/fixtures/net_resolve_programs.rs`，与 `lang-cli` 的 macOS `leaks` 检查共用。
use super::{ExportKind, PathBuf, TestDirectory, export_unit_ir, fs};

#[path = "../../../tests/fixtures/net_resolve_programs.rs"]
mod net_resolve_programs;
use net_resolve_programs::{PRELUDE, PROGRAMS};

#[test]
fn net_resolve_programs_export_verified_sanitizer_ir() {
    let temporary = TestDirectory::create();
    let directory = std::env::var_os("KOVEN_SANITIZER_NET_RESOLVE_ARTIFACTS")
        .map_or_else(|| temporary.join("net-resolve"), PathBuf::from);
    fs::create_dir(&directory).expect("net resolve sanitizer export directory must be new");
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
