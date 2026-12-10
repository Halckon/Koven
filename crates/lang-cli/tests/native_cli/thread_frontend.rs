//! SPEC-0915：`koven.concurrent` 的 `thread`/`Thread<T>`/`join` 前端检查。
//!
//! 只验证 Phase 2–3（`kovenc check`）与构建失败的结构化边界；线程 lowering 属于 ADR-0045 切片 2。
use super::*;

/// 以 JSON 诊断格式检查单文件，返回退出码与全部诊断码。
fn check_codes(name: &str, text: &str) -> (Option<i32>, Vec<String>, String) {
    let directory = TestDirectory::create();
    let source = directory.join(&format!("{name}.ko"));
    fs::write(&source, text).unwrap();
    let output = run([
        OsStr::new("--message-format=json"),
        OsStr::new("check"),
        source.as_os_str(),
    ]);
    let errors = String::from_utf8(output.stderr).unwrap();
    let codes = errors
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|value| value["code"].as_str().map(str::to_owned))
        .collect();
    (output.status.code(), codes, errors)
}

/// Guide 13 的线程表面经 wildcard 或 exact import 都能通过检查；推出的 `T` 交给 `join`。
#[test]
fn imported_thread_surface_checks() {
    for (name, text) in [
        (
            "wildcard",
            r#"import koven.concurrent.*

fun compute(): Int = 40 + 2

fun main(): Unit {
    val worker: Thread<Int> = thread(move { compute() })
    val answer: Int = worker.join()
    println("${answer}")
}
"#,
        ),
        (
            "exact",
            r#"import koven.concurrent.Thread
import koven.concurrent.thread

fun main(): Unit {
    val label = "owned".clone()
    val worker: Thread<String> = thread(move { label.clone() })
    println(worker.join())
}
"#,
        ),
        (
            "implicit-join",
            r#"import koven.concurrent.*

fun main(): Unit {
    val worker = thread(move { 7 })
}
"#,
        ),
    ] {
        let (status, codes, errors) = check_codes(name, text);
        assert_eq!(status, Some(0), "{name}: {codes:?} {errors}");
    }
}

/// 名称只由 import 引入：未 import 时 `thread` 与 `Thread` 都未解析（L0080），不属于内建环境。
#[test]
fn thread_names_require_an_import() {
    let (status, codes, errors) = check_codes(
        "no-import",
        "fun main(): Unit {\n    val worker: Thread<Int> = thread(move { 1 })\n}\n",
    );
    assert_eq!(status, Some(1), "{errors}");
    assert!(codes.iter().all(|code| code == "L0080"), "{errors}");
    assert_eq!(codes.len(), 2, "{errors}");
}

/// 跨线程 effect 与 Transferable：不可转移的 capture 报 L0139，不可转移的结果报 L0141；
/// `Thread<T>` 本身不可转移，也不可复制。
#[test]
fn thread_rejects_non_transferable_values() {
    for (name, text, code) in [
        (
            "rc-capture",
            "import koven.concurrent.*\nfun main(): Unit {\n    val shared = Rc(1)\n    val worker = thread(move { shared.value })\n}\n",
            "L0139",
        ),
        (
            "rc-result",
            "import koven.concurrent.*\nfun main(): Unit {\n    val worker = thread(move { Rc(1) })\n}\n",
            "L0141",
        ),
        (
            "thread-result",
            "import koven.concurrent.*\nfun main(): Unit {\n    val outer = thread(move { thread(move { 1 }) })\n}\n",
            "L0141",
        ),
        (
            "joined-twice",
            "import koven.concurrent.*\nfun main(): Unit {\n    val worker = thread(move { 1 })\n    val first = worker.join()\n    val second = worker.join()\n}\n",
            "L0131",
        ),
    ] {
        let (status, codes, errors) = check_codes(name, text);
        assert_eq!(status, Some(1), "{name}: {errors}");
        assert!(
            codes.iter().any(|actual| actual == code),
            "{name}: {errors}"
        );
    }
}

/// effect 绑定实际标准源中的声明：用户自己同签名的 `thread` 不获得跨线程检查。
#[test]
fn user_thread_function_has_no_cross_thread_effect() {
    let (status, codes, errors) = check_codes(
        "user-thread",
        "fun <T> thread(own body: move () -> T): Int = 0\nfun main(): Unit {\n    val shared = Rc(1)\n    val n = thread(move { shared.value })\n}\n",
    );
    assert_eq!(status, Some(0), "{codes:?} {errors}");
}

/// 本切片不降级线程：构建返回结构化失败而不是 panic。
#[test]
fn thread_build_fails_with_a_structured_error() {
    let directory = TestDirectory::create();
    let source = directory.join("worker.ko");
    fs::write(
        &source,
        "import koven.concurrent.*\nfun main(): Unit {\n    val worker = thread(move { 1 })\n    val n = worker.join()\n}\n",
    )
    .unwrap();
    let executable = directory.join("worker");
    let output = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    let errors = String::from_utf8(output.stderr).unwrap();
    // 失败须来自后端边界（而非用法错误或前端诊断），且不 panic。
    assert_eq!(output.status.code(), Some(2), "{errors}");
    assert!(errors.contains("native build failed"), "{errors}");
    assert!(!errors.contains("panicked"), "{errors}");
}

/// 以项目模式检查多个源文件（路径相对 `src`），返回退出码与 stderr。
fn check_project(files: &[(&str, &str)]) -> (Option<i32>, String) {
    let directory = TestDirectory::create();
    for (relative, text) in files {
        let path = directory.join(&format!("src/{relative}"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
    }
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"thread-names\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    let output = run([
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    (
        output.status.code(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

/// 导出的 `Thread` 与源码声明遵守同一套 import 冲突规则：不能借导出静默压过
/// wildcard 歧义（L0151）、exact 冲突或同 package 的同名声明（L0150）。
#[test]
fn exported_thread_obeys_import_conflict_rules() {
    const LIB: (&str, &str) = (
        "lib/L.ko",
        "package lib\npublic class Thread<T>(val v: Int)\n",
    );
    for (name, files, code) in [
        (
            "wildcard",
            vec![
                LIB,
                (
                    "app/Main.ko",
                    "package app\nimport lib.*\nimport koven.concurrent.*\nfun keep(w: Thread<Int>): Unit {}\nfun main(): Unit {}\n",
                ),
            ],
            "L0151",
        ),
        (
            "exact-after",
            vec![
                LIB,
                (
                    "app/Main.ko",
                    "package app\nimport lib.Thread\nimport koven.concurrent.Thread\nfun main(): Unit {}\n",
                ),
            ],
            "L0150",
        ),
        (
            "exact-before",
            vec![
                LIB,
                (
                    "app/Main.ko",
                    "package app\nimport koven.concurrent.Thread\nimport lib.Thread\nfun main(): Unit {}\n",
                ),
            ],
            "L0150",
        ),
        (
            "local",
            vec![(
                "app/Main.ko",
                "package app\nimport koven.concurrent.Thread\nclass Thread<T>(val v: Int)\nfun main(): Unit {}\n",
            )],
            "L0150",
        ),
        (
            "forged-package",
            vec![
                (
                    "koven/concurrent/F.ko",
                    "package koven.concurrent\nclass Thread<T>(val v: Int)\n",
                ),
                ("app/Main.ko", "package app\nfun main(): Unit {}\n"),
            ],
            "L0150",
        ),
    ] {
        let (status, errors) = check_project(&files);
        assert_eq!(status, Some(1), "{name}: {errors}");
        assert!(
            errors.contains(&format!("error[{code}]")),
            "{name}: {errors}"
        );
    }
}

/// exact import 的别名与源码声明一样遮蔽内建名。
#[test]
fn exported_thread_alias_shadows_builtin_names() {
    let (status, codes, errors) = check_codes(
        "alias",
        "import koven.concurrent.Thread as Int\nimport koven.concurrent.thread\nfun main(): Unit {\n    val worker: Int<Long> = thread(move { 1L })\n}\n",
    );
    assert_eq!(status, Some(0), "{codes:?} {errors}");
}

/// `Thread` 只能由 `thread` 创建：构造调用报结构化诊断（L0143），不进入内部错误。
#[test]
fn thread_is_not_constructible() {
    let (status, codes, errors) = check_codes(
        "construct",
        "import koven.concurrent.*\nfun main(): Unit {\n    val worker = Thread(1)\n}\n",
    );
    assert_eq!(status, Some(1), "{errors}");
    assert!(codes.iter().any(|code| code == "L0143"), "{errors}");
}
