//! SPEC-0951：泛型 class 的 companion 泛型工厂（`Box2.of(v)`）经普通 Unit → Refine 原生构建运行。
//! 每个程序都在单文件与 `package app` 项目两种入口各 build + 运行一次。
use super::*;

/// 单文件 `kovenc build` 与 `package app` 项目 `kovenc build --entry app.main` 各构建并运行一次。
fn assert_single_and_package_build_run(program: &str, stdout: &[u8]) {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(&source, program).expect("source write");
    let single = directory.join("single");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        single.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "single build: {built:?}");

    let root = directory.join("project");
    fs::create_dir_all(root.join("src/app")).expect("project source root");
    fs::write(
        root.join("src/app/Main.ko"),
        format!("package app\n{program}"),
    )
    .expect("project source write");
    let manifest = root.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"companion-factory\"\nsource-roots = [\"src\"]\n",
    )
    .expect("project manifest write");
    let project = directory.join("project-bin");
    let built = run([
        OsStr::new("build"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
        OsStr::new("-o"),
        project.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "project build: {built:?}");

    for executable in [&single, &project] {
        let executed = Command::new(executable).output().expect("native run");
        assert_eq!(executed.status.code(), Some(0), "{executed:?}");
        assert_eq!(executed.stdout, stdout, "{executed:?}");
        assert!(executed.stderr.is_empty(), "{executed:?}");
    }
}

/// 用户复现：Int 实参经 companion 泛型工厂构造 `Box2<Int>`，字段读回原值。
#[test]
fn generic_companion_factory_builds_with_int_argument_in_both_entries() {
    assert_single_and_package_build_run(
        r#"class Box2<T>(val v: T) { companion { fun <T> of(own v: T): Box2<T> = Box2(v) } }
fun main(): Unit { val b = Box2.of(3); if (b.v == 3) { println("ok") } }
"#,
        b"ok\n",
    );
}

/// String 实参：`own` 形参把 String owner 移交进 `Box2<String>`，调用方读取后正常释放。
#[test]
fn generic_companion_factory_builds_with_string_argument_in_both_entries() {
    assert_single_and_package_build_run(
        r#"class Box2<T>(val v: T) { companion { fun <T> of(own v: T): Box2<T> = Box2(v) } }
fun main(): Unit { val b = Box2.of("hi"); println(b.v) }
"#,
        b"hi\n",
    );
}

/// 第二层根因的独立证据：泛型调用返回的 `Box2<String>` 局部借出 String 字段（`println(b.v)`）
/// 经 concrete 字段布局定位 heap 字段，与 companion 无关；借用后 owner 仍可再次读取。
#[test]
fn generic_factory_result_lends_its_string_field_in_both_entries() {
    assert_single_and_package_build_run(
        r#"class Box2<T>(val v: T)
fun <T> make(own v: T): Box2<T> = Box2(v)
fun main(): Unit { val b = make("hi"); println(b.v); println(b.v) }
"#,
        b"hi\nhi\n",
    );
}
