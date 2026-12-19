//! SPEC-0954：可空值按存在位分支后在两条边上汇合——可空 Copyable 标量主体的 `when`
//! 与调用临时值作 `?.` 接收者。每个程序在单文件与项目（`package app`）两种入口各跑一次。
use super::{OsStr, TestDirectory, bounded_iteration_run, fs, run};

/// 单文件 `build` 与项目 `build --entry app.main` 两个入口构建并运行，断言 stdout 一致。
fn assert_both_entries(program: &str, stdout: &[u8]) {
    let dir = TestDirectory::create();
    let single = dir.join("single.ko");
    fs::write(&single, program).unwrap();
    fs::create_dir_all(dir.join("src/app")).unwrap();
    fs::write(
        dir.join("src/app/Main.ko"),
        format!("package app\n{program}"),
    )
    .unwrap();
    let manifest = dir.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"nullable-join\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    for label in ["single", "project"] {
        let executable = dir.join(label);
        let built = if label == "single" {
            run([
                OsStr::new("build"),
                single.as_os_str(),
                OsStr::new("-o"),
                executable.as_os_str(),
            ])
        } else {
            run([
                OsStr::new("build"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("app.main"),
                OsStr::new("-o"),
                executable.as_os_str(),
            ])
        };
        assert_eq!(built.status.code(), Some(0), "{label}: {built:?}");
        let launched = bounded_iteration_run::run(&executable);
        assert_eq!(launched.status.code(), Some(0), "{label}: {launched:?}");
        assert_eq!(
            String::from_utf8_lossy(&launched.stdout),
            String::from_utf8_lossy(stdout),
            "{label}"
        );
        assert!(launched.stderr.is_empty(), "{label}: {launched:?}");
    }
}

/// 非目标形态必须在构建时以结构化 UnsupportedNode 拒绝，而不是 InvalidModel 或崩溃。
fn assert_unsupported(program: &str) {
    let dir = TestDirectory::create();
    let single = dir.join("single.ko");
    fs::write(&single, program).unwrap();
    let executable = dir.join("single");
    let built = run([
        OsStr::new("build"),
        single.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(2), "{built:?}");
    let stderr = String::from_utf8_lossy(&built.stderr);
    assert!(stderr.contains("UnsupportedNode"), "{built:?}");
    assert!(!stderr.contains("InvalidModel"), "{built:?}");
}

/// `Int?` 主体：null、等值与 else 三类分支在表达式位置各自命中；0 是合法载荷，不得当作缺值。
#[test]
fn nullable_int_when_selects_null_value_and_else_arms() {
    assert_both_entries(
        r#"
fun f(x: Int?): String = when (x) { null -> "none"; 1 -> "one"; else -> "other" }
fun g(x: Int?): String = when (x) { 0 -> "zero"; null -> "none"; 2, 3 -> "few"; else -> "many" }
fun main(): Unit {
    println(f(null))
    println(f(1))
    println(f(5))
    println(g(0))
    println(g(null))
    println(g(3))
    println(g(9))
}
"#,
        b"none\none\nother\nzero\nnone\nfew\nmany\n",
    );
}

/// 语句位置（无 else 的 Unit when）与局部主体；`Long?`、`Char?` 走同一存在位分支。
#[test]
fn nullable_scalar_when_runs_in_statement_position_for_long_and_char() {
    assert_both_entries(
        r#"
fun show(x: Long?): Unit {
    when (x) {
        null -> println("no long")
        7L -> println("seven")
    }
}
fun letter(c: Char?): String = when (c) { 'a' -> "a"; null -> "nothing"; else -> "char" }
fun main(): Unit {
    show(null)
    show(7L)
    show(8L)
    val local: Int? = 4
    when (local) {
        null -> println("absent")
        4 -> println("four")
        else -> println("else")
    }
    println(letter('a'))
    println(letter(null))
    println(letter('z'))
}
"#,
        b"no long\nseven\nfour\na\nnothing\nchar\n",
    );
}

/// `Boolean?` 与两分支 `null -> / else ->`（由描述符驱动）在形参主体、String 结果下同样运行。
#[test]
fn nullable_boolean_and_null_else_when_with_string_result() {
    assert_both_entries(
        r#"
fun b(x: Boolean?): String = when (x) { null -> "unknown"; true -> "yes"; else -> "no" }
fun p(x: Int?): String = when (x) { null -> "none"; else -> "some" }
fun main(): Unit {
    println(b(null))
    println(b(true))
    println(b(false))
    println(p(null))
    println(p(0))
}
"#,
        b"unknown\nyes\nno\nnone\nsome\n",
    );
}

/// 未命中 null 的分支中主体已窄化为 inner，可直接参与运算；调用临时值主体只求值一次。
#[test]
fn nullable_int_when_narrows_the_subject_and_accepts_call_temporaries() {
    assert_both_entries(
        r#"
fun pick(k: Int): Int? {
    println("pick ${k}")
    return if (k == 0) null else k
}
fun f(x: Int?): Int = when (x) { null -> 0; 1 -> 10; else -> x + 1 }
fun main(): Unit {
    println("${f(null)} ${f(1)} ${f(5)}")
    println(when (pick(0)) { null -> "none"; 2 -> "two"; else -> "x" })
    println(when (pick(2)) { null -> "none"; 2 -> "two"; else -> "x" })
}
"#,
        b"0 10 6\npick 0\nnone\npick 2\ntwo\n",
    );
}

/// 可空 String 主体的多分支 when 不在本片范围：仍以结构化 UnsupportedNode 拒绝。
#[test]
fn nullable_string_multi_arm_when_stays_structurally_rejected() {
    assert_unsupported(
        r#"
fun f(x: String?): String = when (x) { null -> "none"; "a" -> "a"; else -> "other" }
fun main(): Unit { println(f(null)) }
"#,
    );
}

/// 调用临时值作 `?.` 接收者：非空边读取字段后析构临时值恰好一次（先于后续语句），
/// null 边不析构任何对象；结果可直接参与 Elvis 与等值判断。
#[test]
fn safe_member_on_call_temporary_drops_the_receiver_once() {
    assert_both_entries(
        r#"
class R(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(k: Int): R? {
    if (k == 0) { return null }
    return R(k)
}
fun main(): Unit {
    val a = make(3)?.n
    println("${a ?: -1}")
    val b = make(0)?.n
    println("${b ?: -1}")
    if (make(5)?.n == 5) { println("ok") }
    println("${(make(0))?.n ?: -2}")
    println("end")
}
"#,
        b"drop 3\n3\n-1\ndrop 5\nok\n-2\nend\n",
    );
}

/// 表达式体、return 中的 Elvis 与循环体内的调用临时值 receiver：每个非空临时值析构恰好一次。
#[test]
fn safe_member_on_call_temporary_in_bodies_returns_and_loops() {
    assert_both_entries(
        r#"
class R(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(k: Int): R? {
    if (k == 0) { return null }
    return R(k)
}
fun g(k: Int): Int? = make(k)?.n
fun h(k: Int): Int { return make(k)?.n ?: -9 }
fun main(): Unit {
    println("${g(4) ?: -1}")
    println("${h(0)}")
    var i = 0
    while (i < 2) {
        val v = make(i)?.n
        println("${v ?: -1}")
        i = i + 1
    }
}
"#,
        b"drop 4\n4\n-9\n-1\ndrop 1\n1\n",
    );
}

/// 不可空调用临时值与构造临时值作 `?.` receiver：读取字段后析构临时值恰好一次。
#[test]
fn safe_member_on_non_null_call_temporary_drops_the_receiver_once() {
    assert_both_entries(
        r#"
class R(val n: Int) { deinit() { println("drop ${this.n}") } }
fun mk(): R = R(1)
fun main(): Unit {
    val a = mk()?.n
    println("${a ?: -1}")
    val b = R(2)?.n
    println("${b ?: -1}")
}
"#,
        b"drop 1\n1\ndrop 2\n2\n",
    );
}

/// 方法调用结果作临时 receiver：非空边读取后析构一次，null 边不析构。
#[test]
fn safe_member_on_method_call_temporary_drops_the_receiver_once() {
    assert_both_entries(
        r#"
class R(val n: Int) { deinit() { println("drop ${this.n}") } }
class F(val k: Int) {
    fun make(): R? = if (this.k == 0) null else R(this.k)
}
fun main(): Unit {
    val f1 = F(2)
    val a = f1.make()?.n
    println("${a ?: -1}")
    val f0 = F(0)
    val b = f0.make()?.n
    println("${b ?: -1}")
}
"#,
        b"drop 2\n2\n-1\n",
    );
}
