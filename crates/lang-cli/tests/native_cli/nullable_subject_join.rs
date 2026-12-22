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

/// N02：可空 `String?` 主体的多分支 `when`：`null`、字符串字面量（含空串 `""` 与逗号多选）
/// 与 `else` 分支在 Borrow 形参、owned 局部变量、语句位置与调用临时值上均正确分派并清理。
#[test]
fn nullable_string_multi_arm_when_selects_null_literals_and_else() {
    assert_both_entries(
        r#"
fun classify(x: String?): String = when (x) {
    null -> "none"
    "" -> "empty"
    "a", "b" -> "ab"
    else -> "other"
}
fun litFirst(x: String?): String = when (x) {
    "hi" -> "greet"
    null, "bye" -> "end"
    else -> "other"
}
fun noNullArm(x: String?): String = when (x) {
    "yes" -> "ok"
    else -> "no"
}
fun main(): Unit {
    println(classify(null))
    println(classify(""))
    println(classify("a"))
    println(classify("b"))
    println(classify("z"))
    println(litFirst("hi"))
    println(litFirst(null))
    println(litFirst("bye"))
    println(litFirst("x"))
    println(noNullArm(null))
    println(noNullArm("yes"))
}
"#,
        b"none\nempty\nab\nab\nother\ngreet\nend\nend\nother\nno\nok\n",
    );
}

/// 借入的比较值在提前命中和最终失配后仍可读取。临时主体只求值一次。
const SHARED_SELECTOR: &str = r#"
fun pick(k: Int): String? {
    println("pick ${k}")
    if (k == 0) return null
    return "item-${k}"
}
fun classify(x: String?, key: String): String = when (x) {
    key -> "hit"
    null -> "nil"
    "item-2" -> "literal"
    else -> "miss"
}
fun compare(k: Int, key: String) {
    when (pick(k)) {
        null -> println("nil")
        "item-1", ((key)) -> println("either")
    }
    println(key)
}
fun main() {
    val key = "item-2".clone()
    println(classify(null, ""))
    println(classify("", ""))
    println(classify(key, key))
    println(classify("item-2", "other"))
    println(classify("missed", key))
    compare(0, key)
    compare(1, key)
    compare(2, key)
    compare(3, key)
    println(key)
}
"#;
const SHARED_SELECTOR_OUTPUT: &[u8] = b"nil\nhit\nhit\nliteral\nmiss\npick 0\nnil\nitem-2\npick 1\neither\nitem-2\npick 2\neither\nitem-2\npick 3\nitem-2\nitem-2\n";

#[test]
fn nullable_string_when_reuses_shared_selectors_and_drops_temporary_subjects() {
    assert_both_entries(SHARED_SELECTOR, SHARED_SELECTOR_OUTPUT);
}

/// 调用与插值候选继续沿原有所有权路径检查，未调用的声明不能阻断主程序。
#[test]
fn nullable_string_when_does_not_defer_unused_computed_selectors() {
    assert_both_entries(
        r#"
fun unused(x: String?, y: String): Int = when (x) { y -> 1; else -> 0 }
fun computed(x: String?, y: String): Int = when (x) { y, y.clone() -> 1; else -> 0 }
fun template(x: String?, y: String): Int = when (x) { "${y}" -> 1; else -> 0 }
fun main(): Unit { println("ok") }
"#,
        b"ok\n",
    );
}

/// N02：owned 局部 `String?`（dead 与 live-after）、语句位置（无 `else`）与调用临时值（只求值一次）。
#[test]
fn nullable_string_when_handles_owned_locals_statements_and_temporaries() {
    assert_both_entries(
        r#"
fun pick(k: Int): String? {
    println("pick ${k}")
    return when (k) {
        0 -> null
        1 -> "one"
        else -> "other"
    }
}
fun show(x: String?): Unit {
    when (x) {
        null -> println("nil")
        "go" -> println("go!")
    }
}
fun main(): Unit {
    val dead: String? = "hit"
    println(when (dead) { null -> "n"; "hit" -> "h"; else -> "o" })
    val kept: String? = "keep"
    val tag = when (kept) { "x" -> "x"; null -> "n"; else -> "e" }
    val after = when (kept) { null -> "none"; "keep" -> "alive"; else -> "other" }
    println("${tag}:${after}")
    show(null)
    show("go")
    show("skip")
    println(when (pick(0)) { null -> "zero"; "one" -> "1"; else -> "more" })
    println(when (pick(1)) { null -> "zero"; "one" -> "1"; else -> "more" })
    println(when (pick(2)) { null -> "zero"; "one" -> "1"; else -> "more" })
}
"#,
        b"h\ne:alive\nnil\ngo!\npick 0\nzero\npick 1\n1\npick 2\nmore\n",
    );
}

/// 只有排除 null 且未命中字面量时才借用非空载荷。空串也是有效载荷。
#[test]
fn nullable_string_multi_arm_when_borrows_the_narrowed_else_subject() {
    assert_both_entries(
        r#"
fun take(s: String): Int { println(s); return 2 }
fun f(x: String?): Int = when (x) { null -> 0; "a" -> 1; else -> take(x) }
fun main(): Unit {
    println("${f(null)}")
    println("${f("a")}")
    println("${f("")}")
    println("${f("other")}")
}
"#,
        b"0\n1\n\n2\nother\n2\n",
    );
}

/// 读完非空视图后仍可使用原有的堆字符串，且后置的 null 条件同样能排除空值。
#[test]
fn nullable_string_multi_arm_when_keeps_the_owner_after_an_else_borrow() {
    assert_both_entries(
        r#"
fun show(s: String): Unit { println(s) }
fun pick(k: Int): String? = if (k == 0) null else "item-${k}"
fun f(k: Int): Unit {
    val x = pick(k)
    when (x) { "item-1" -> println("one"); null -> println("none"); else -> show(x) }
    if (x != null) { println(x) }
}
fun main(): Unit { f(0); f(1); f(2) }
"#,
        b"none\none\nitem-1\nitem-2\nitem-2\n",
    );
}

/// 重赋值后的非空实参由新的 if 证明，旧主体是否在写入前被借用不应影响新值。
#[test]
fn nullable_string_multi_arm_when_rechecks_the_reassigned_subject() {
    assert_both_entries(
        r#"
fun pick(k: Int): String? = if (k == 0) null else "item-${k}"
fun replace(k: Int): Unit {
    var x = pick(k)
    when (x) {
        null -> {}
        "b" -> {}
        else -> { x = pick(k + 1); if (x == null) return; println(x) }
    }
}
fun readThenReplace(k: Int): Unit {
    var x = pick(k)
    when (x) {
        null -> {}
        "b" -> {}
        else -> { println(x); x = pick(k - 1); if (x == null) return; println(x) }
    }
}
fun main() { replace(0); replace(1); readThenReplace(1); readThenReplace(2) }
"#,
        b"item-2\nitem-1\nitem-2\nitem-1\n",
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

/// N02：插值产生有堆存储的主体。调用临时值只求值一次，具名值命中与未命中后仍可读。
const DYNAMIC_NULLABLE_WHEN: &str = r#"
fun pick(k: Int): String? {
    println("pick ${k}")
    if (k == 0) { return null }
    if (k == 1) { return "" }
    return "item-${k}"
}

fun temporary(k: Int): Unit {
    println(when (pick(k)) { "item-2" -> "hit"; "" -> "empty"; null -> "none"; else -> "miss" })
}

fun named(k: Int): Unit {
    val kept = pick(k)
    println(when (kept) { null -> "none"; "item-2" -> "hit"; else -> "miss" })
    if (kept != null) { println(kept) }
}

fun main(): Unit {
    temporary(0)
    temporary(1)
    temporary(2)
    temporary(3)
    named(2)
    named(3)
}
"#;
const DYNAMIC_NULLABLE_OUTPUT: &[u8] = b"pick 0\nnone\npick 1\nempty\npick 2\nhit\npick 3\nmiss\npick 2\nhit\nitem-2\npick 3\nmiss\nitem-3\n";

#[test]
fn nullable_string_when_keeps_dynamic_named_values_and_evaluates_calls_once() {
    assert_both_entries(DYNAMIC_NULLABLE_WHEN, DYNAMIC_NULLABLE_OUTPUT);
}

/// SPEC-1190 (N02)：`String` / `String?` 主体的 `when` 支持插值字符串候选与借用 `String` 形参候选。
#[test]
fn string_when_accepts_interpolated_and_borrowed_candidates() {
    assert_both_entries(
        r#"
fun f(s: String?, prefix: String): Int = when (s) {
    null -> 0
    "${prefix}-1" -> 1
    "a-${2}", "hi" -> 2
    else -> 3
}
fun g(s: String, prefix: String): Int = when (s) {
    prefix -> 0
    "${prefix}-2" -> 1
    else -> 2
}
fun main(): Unit {
    println("${f(null, "a")} ${f("a-1", "a")} ${f("a-2", "a")} ${f("hi", "a")} ${f("z", "a")}")
    println("${g("p", "p")} ${g("p-2", "p")} ${g("x", "p")}")
}
"#,
        b"0 1 2 2 3
0 1 2
",
    );
}

/// SPEC-1191 (N02)：`String` / `String?` 主体的 `when` 支持返回 `String` 的调用与方法调用候选。
#[test]
fn string_when_accepts_call_candidates() {
    assert_both_entries(
        r#"
fun make(x: String): String = x.clone()
fun f(s: String?, y: String): Int = when (s) {
    null -> 0
    make("ok") -> 1
    y.clone() -> 2
    else -> 3
}
fun g(s: String, y: String): Int = when (s) {
    make("hi") -> 0
    y.clone() -> 1
    else -> 2
}
fun main(): Unit {
    println("${f(null, "k")} ${f("ok", "k")} ${f("k", "k")} ${f("z", "k")}")
    println("${g("hi", "m")} ${g("m", "m")} ${g("x", "m")}")
}
"#,
        b"0 1 2 3
0 1 2
",
    );
}

#[cfg(target_os = "macos")]
#[test]
fn nullable_string_when_releases_dynamic_values_on_both_entries() {
    let failures = super::macos_leaks::check_programs(
        "",
        &[
            (
                "nullable_when",
                DYNAMIC_NULLABLE_WHEN,
                DYNAMIC_NULLABLE_OUTPUT,
            ),
            ("shared_selector", SHARED_SELECTOR, SHARED_SELECTOR_OUTPUT),
        ],
        &[],
    );
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// SPEC-1209 (N02)：非空 `String` 主体 `when` 复用共享 `String` 形参候选（含临时主体只求值一次与 `else`）。
#[test]
fn non_null_string_when_reuses_shared_parameter_selectors() {
    assert_both_entries(
        r#"
fun pick(k: Int): String {
    println("pick ${k}")
    return if (k == 0) "item-0" else "item-${k}"
}
fun classify(s: String, expected: String): Int = when (s) {
    expected -> 1
    "c" -> 2
    else -> 3
}
fun checkTemp(k: Int, key: String): Unit {
    when (pick(k)) {
        "item-0", ((key)) -> println("match")
        else -> println("miss")
    }
    println(key)
}
fun main(): Unit {
    val key = "item-2".clone()
    println("${classify("ab", "ab")} ${classify("c", "ab")} ${classify("z", "ab")}")
    checkTemp(0, key)
    checkTemp(2, key)
    checkTemp(3, key)
    println(key)
}
"#,
        b"1 2 3\npick 0\nmatch\nitem-2\npick 2\nmatch\nitem-2\npick 3\nmiss\nitem-2\nitem-2\n",
    );
}

/// SPEC-1210 (N02)：非空 `String` 主体 `when` 支持纯字面量 `+` 拼接临时候选。
#[test]
fn non_null_string_when_supports_literal_concat_candidates() {
    assert_both_entries(
        r#"
fun tag(s: String, expected: String): Int = when (s) {
    "a" + "b" -> 1
    ("c" + "d") + "e" -> 2
    expected -> 3
    "f" -> 4
    else -> 5
}

fun main(): Unit {
    val key = "item-x".clone()
    println("${tag("ab", key)} ${tag("cde", key)} ${tag("item-x", key)} ${tag("f", key)} ${tag("z", key)}")
    println(key)
}
"#,
        b"1 2 3 4 5\nitem-x\n",
    );
}

/// SPEC-1211 (N02)：可空 `String?` 多分支 `when` 在 `null` 之后的值比较分支与 `else` 中均可窄化借用给普通调用。
#[test]
fn nullable_string_when_narrows_in_non_null_comparison_arms() {
    assert_both_entries(
        r#"
fun take(s: String): Int {
    println(s)
    return 1
}

fun classify(x: String?): Int = when (x) {
    null -> 0
    "ab" -> take(x)
    "c" -> take(x)
    else -> take(x)
}

fun main(): Unit {
    println("${classify(null)} ${classify("ab")} ${classify("c")} ${classify("hello")}")
}
"#,
        b"ab\nc\nhello\n0 1 1 1\n",
    );
}

/// SPEC-1212 (N02)：可空 `String?` 主体 `when` 同样支持纯字面量 `+` 拼接临时候选，并可与 `null` / 共享形参 / 非空分支窄化混用。
#[test]
fn nullable_string_when_supports_literal_concat_candidates() {
    assert_both_entries(
        r#"
fun take(s: String): Int = if (s == "z") 9 else 4

fun tag(s: String?, expected: String): Int = when (s) {
    null -> 0
    "a" + "b" -> 1
    ("c" + "d") + "e" -> 2
    expected -> 3
    else -> take(s)
}

fun main(): Unit {
    val key = "item-k".clone()
    println("${tag(null, key)} ${tag("ab", key)} ${tag("cde", key)} ${tag("item-k", key)} ${tag("z", key)} ${tag("other", key)}")
    println(key)
}
"#,
        b"0 1 2 3 9 4\nitem-k\n",
    );
}
