//! SPEC-1032：`koven.net.resolve` 使用的 `struct addrinfo` 偏移与 EAI 常量，与宿主系统头文件逐项核对。
//!
//! 用 `cc` 编译一个只包含 `<netdb.h>` 的 C 程序打印实际值，再与编译器构建时取自 `libc` 的表比较；
//! Linux 与 macOS CI 各跑一次，macOS 上 `ai_canonname` 在 `ai_addr` 之前、EAI 码为正数，这里逐项确认。
//! `cc` 不可用时跳过（打印原因）。
use super::{
    ADDRINFO_SIZE, AI_ADDR, AI_ADDRLEN, AI_FAMILY, AI_NEXT, AI_SOCKTYPE, EAI_ADDRFAMILY, EAI_TABLE,
    HOST_NOT_FOUND, RESOLVE_AGAIN, RESOLVE_FAIL, RESOLVE_MEMORY, RESOLVE_SYSTEM,
};
use std::process::Command;

const PROBE: &str = r#"
#include <netdb.h>
#include <stddef.h>
#include <stdio.h>
#include <sys/socket.h>

int main(void) {
    printf("size %zu\n", sizeof(struct addrinfo));
    printf("ai_family %zu\n", offsetof(struct addrinfo, ai_family));
    printf("ai_socktype %zu\n", offsetof(struct addrinfo, ai_socktype));
    printf("ai_addrlen %zu\n", offsetof(struct addrinfo, ai_addrlen));
    printf("ai_addr %zu\n", offsetof(struct addrinfo, ai_addr));
    printf("ai_next %zu\n", offsetof(struct addrinfo, ai_next));
    printf("EAI_NONAME %d\n", EAI_NONAME);
    printf("EAI_NODATA %d\n", EAI_NODATA);
    printf("EAI_ADDRFAMILY %d\n", EAI_ADDRFAMILY);
    printf("EAI_AGAIN %d\n", EAI_AGAIN);
    printf("EAI_FAIL %d\n", EAI_FAIL);
    printf("EAI_MEMORY %d\n", EAI_MEMORY);
    printf("EAI_SYSTEM %d\n", EAI_SYSTEM);
    return 0;
}
"#;

#[test]
fn addrinfo_layout_and_eai_codes_match_the_host_headers() {
    if Command::new("cc").arg("--version").output().is_err() {
        eprintln!("skipping: `cc` is unavailable, cannot compile the netdb.h probe");
        return;
    }
    let directory = std::env::temp_dir().join(format!(
        "koven-resolve-abi-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let source = directory.join("probe.c");
    let binary = directory.join("probe");
    std::fs::write(&source, PROBE).unwrap();
    // glibc 的 EAI_NODATA／EAI_ADDRFAMILY 是 GNU 扩展。
    let compiled = Command::new("cc")
        .args(["-D_GNU_SOURCE", "-o"])
        .arg(&binary)
        .arg(&source)
        .output()
        .expect("cc must start");
    assert!(compiled.status.success(), "{compiled:?}");
    let output = Command::new(&binary).output().expect("probe must run");
    std::fs::remove_dir_all(&directory).unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let value = |key: &str| -> i64 {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix(' ')?.parse().ok())
            .unwrap_or_else(|| panic!("{key} missing from {text}"))
    };
    assert_eq!(value("size"), i64::from(ADDRINFO_SIZE));
    for (key, offset) in [
        ("ai_family", AI_FAMILY),
        ("ai_socktype", AI_SOCKTYPE),
        ("ai_addrlen", AI_ADDRLEN),
        ("ai_addr", AI_ADDR),
        ("ai_next", AI_NEXT),
    ] {
        assert_eq!(value(key) as u64, offset, "{key}");
    }
    assert_eq!(value("EAI_ADDRFAMILY"), i64::from(EAI_ADDRFAMILY));
    let expected = [
        ("EAI_NONAME", HOST_NOT_FOUND),
        ("EAI_NODATA", HOST_NOT_FOUND),
        ("EAI_ADDRFAMILY", HOST_NOT_FOUND),
        ("EAI_AGAIN", RESOLVE_AGAIN),
        ("EAI_FAIL", RESOLVE_FAIL),
        ("EAI_MEMORY", RESOLVE_MEMORY),
        ("EAI_SYSTEM", RESOLVE_SYSTEM),
    ];
    assert_eq!(EAI_TABLE.len(), expected.len());
    for ((code, status), (key, expected_status)) in EAI_TABLE.into_iter().zip(expected) {
        assert_eq!(i64::from(code), value(key), "{key}");
        assert_eq!(status, expected_status, "{key}");
    }
}
