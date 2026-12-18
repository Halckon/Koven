//! SPEC-1031：NET3 回环程序（已连接 UDP 与区间读写）导出 ASan／LSan 输入（与 NET0／NET1／NET2 同一导出器）。
//!
//! 程序取自 `lang-cli` 的 `net_udp_connected`／`net_range` 测试中不需要宿主对端、也不依赖 ICMP 不可达报告
//! 的部分。两个入口都导出；输出不含随机端口。程序文本在 `tests/fixtures/net_udp_connected_programs.rs`，
//! 与 `lang-cli` 的 macOS `leaks` 检查共用。
use super::{ExportKind, PathBuf, TestDirectory, export_unit_ir, fs};

#[path = "../../../tests/fixtures/net_udp_connected_programs.rs"]
mod net_udp_connected_programs;
use net_udp_connected_programs::{PRELUDE, PROGRAMS};

#[test]
fn net_udp_connected_programs_export_verified_sanitizer_ir() {
    let temporary = TestDirectory::create();
    let directory = std::env::var_os("KOVEN_SANITIZER_NET_UDP_CONNECTED_ARTIFACTS")
        .map_or_else(|| temporary.join("net-udp-connected"), PathBuf::from);
    fs::create_dir(&directory).expect("net udp connected sanitizer export directory must be new");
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
