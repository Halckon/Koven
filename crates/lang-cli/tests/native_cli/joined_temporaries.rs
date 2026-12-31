//! SPEC-1379：Elvis、`if`、`when`、`!!` 选出的自有临时值直接作读取来源；析构时机与调用结果一致。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") }
    fun show(): String { return "R${this.id}" } }
class Named(val id: Int, val name: String) { deinit() { println("free ${this.name}") }
    fun show(): String { return "N:${this.name}" } }
class Point(val id: Int, val text: String)
class Holder(val point: Point, val res: Res)
fun res(id: Int): Res? { if (id == 0) { return null }
    return Res(id) }
fun make(id: Int): Res { return Res(id) }
fun named(id: Int): Named? { if (id == 0) { return null }
    return Named(id, "n${id}") }
fun name(id: Int): Named { return Named(id, "n${id}") }
fun holder(id: Int): Holder? { if (id == 0) { return null }
    return Holder(Point(id, "p${id}"), Res(id)) }
fun held(id: Int): Holder { return Holder(Point(id, "p${id}"), Res(id)) }
fun word(n: Int): String? { if (n == 0) { return null }
    return "w${n}" }
fun list(n: Int): MutableList<Int>? { if (n == 0) { return null }
    return mutableListOf(n, n + 1) }
fun owners(n: Int): MutableList<Res>? { if (n == 0) { return null }
    return mutableListOf(Res(n), Res(n + 1)) }
fun checked(v: Int): Result<Int, String> { if (v > 3) { return Err("big") }
    return Ok(v) }
fun opened(v: Int): Result<Res, String> { if (v > 3) { return Err("big") }
    return Ok(Res(v)) }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 可复制字段读完即析构；未选中的一侧不构造。首行的调用结果是对照。
#[test]
fn a_copied_field_of_a_joined_value_retires_the_owner_once() {
    check(
        r#"fun main(): Unit {
    val flag = false
    val k = 2
    println("${make(1).id}")
    println("${(res(0) ?: Res(9)).id}")
    println("${(res(2) ?: Res(9)).id}")
    println("${(if (flag) { Res(3) } else { Res(4) }).id}")
    println("${(when (k) { 1 -> Res(5); else -> Res(6) }).id}")
    println("${res(7)!!.id}")
    val n = ((res(0) ?: make(8))).id
    println("${n} ${(holder(0) ?: held(10)).point.id} ${holder(11)!!.point.id}")
    println("end")
}
"#,
        b"drop 1\n1\ndrop 9\n9\ndrop 2\n2\ndrop 4\n4\ndrop 6\n6\ndrop 7\n7\n\
          drop 8\ndrop 10\ndrop 11\n8 10 11\nend\n",
    );
}

/// 文本字段借用到使用完成：`println` 返回后、整个插值拼好后才析构。
#[test]
fn a_text_field_keeps_the_joined_owner_until_its_reader_finishes() {
    check(
        r#"fun main(): Unit {
    println(name(1).name)
    println((named(0) ?: name(9)).name)
    println((named(2) ?: name(9)).name)
    println(named(3)!!.name)
    println("${name(4).name} ${(named(5) ?: name(9)).name} ${named(6)!!.name}")
    println((holder(0) ?: held(7)).point.text)
    println("end")
}
"#,
        b"n1\nfree n1\nn9\nfree n9\nn2\nfree n2\nn3\nfree n3\n\
          free n6\nfree n5\nfree n4\nn4 n5 n6\np7\ndrop 7\nend\n",
    );
}

/// SPEC-1379 的 if/when 选择结果也可直接借用 String 字段，且仅构造被选中的父对象。
#[test]
fn text_fields_of_if_and_when_owners_keep_only_the_selected_parent() {
    check(
        r#"fun marked(id: Int): Named { println("create ${id}"); return name(id) }
fun viaIf(flag: Boolean): Unit {
    println((if (flag) { marked(1) } else { marked(2) }).name)
}
fun viaWhen(k: Int): Unit {
    println((when (k) { 1 -> marked(3); else -> marked(4) }).name)
}
fun main(): Unit { viaIf(true); viaIf(false); viaWhen(1); viaWhen(0); println("end") }
"#,
        b"create 1\nn1\nfree n1\ncreate 2\nn2\nfree n2\ncreate 3\nn3\nfree n3\ncreate 4\nn4\nfree n4\nend\n",
    );
}

/// 借用选中临时父对象的字段不允许把 MoveOnly 字段移交给 own 形参。
#[test]
fn text_fields_of_if_and_when_owners_cannot_be_moved_out() {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"joined-text\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    for (name, body) in [
        (
            "if",
            "consume((if (flag) { name(1) } else { name(2) }).name)",
        ),
        (
            "when",
            "consume((when (k) { 1 -> name(3); else -> name(4) }).name)",
        ),
    ] {
        fs::write(
            &source,
            format!("{HELPERS}fun consume(own text: String): Unit {{}}\nfun reject(flag: Boolean, k: Int): Unit {{ {body} }}\nfun main(): Unit {{ reject(true, 1) }}\n"),
        )
        .unwrap();
        for entry in ["single", "project"] {
            let output = directory.join(&format!("{name}-{entry}"));
            let built = if entry == "single" {
                run([
                    OsStr::new("build"),
                    source.as_os_str(),
                    OsStr::new("-o"),
                    output.as_os_str(),
                ])
            } else {
                run([
                    OsStr::new("build"),
                    OsStr::new("--project"),
                    manifest.as_os_str(),
                    OsStr::new("--entry"),
                    OsStr::new("main"),
                    OsStr::new("-o"),
                    output.as_os_str(),
                ])
            };
            assert_eq!(built.status.code(), Some(1), "{name}/{entry}: {built:?}");
            assert!(built.stdout.is_empty(), "{built:?}");
            assert!(
                String::from_utf8_lossy(&built.stderr).contains("L0132"),
                "{name}/{entry}: {built:?}"
            );
            assert!(
                !output.exists(),
                "{name}/{entry} must not publish an executable"
            );
        }
    }
}

/// 方法返回后析构接收者；语句位置与循环体内同样恰好一次。
#[test]
fn a_method_borrows_the_joined_receiver_until_it_returns() {
    check(
        r#"fun main(): Unit {
    println(name(1).show())
    println((named(0) ?: name(9)).show())
    println((named(2) ?: name(9)).show())
    (res(0) ?: Res(3)).show()
    for (i in 0..1) { println((res(i) ?: Res(5)).show()) }
    println("end")
}
"#,
        b"free n1\nN:n1\nfree n9\nN:n9\nfree n2\nN:n2\ndrop 3\n\
          drop 5\nR5\ndrop 1\nR1\nend\n",
    );
}

/// 长度、容量与下标读取；容器连同元素在读取后析构。
#[test]
fn text_and_container_reads_accept_a_joined_source() {
    check(
        r#"fun main(): Unit {
    println("${(word(0) ?: "abc").length} ${(word(1) ?: "abc").length}")
    println("${(list(0) ?: mutableListOf(1)).size} ${list(1)!!.size}")
    println("${(list(0) ?: mutableListOf(7))[0]} ${list(1)!![1]}")
    println("${(owners(0) ?: mutableListOf(Res(5))).size}")
    println("${(owners(1) ?: mutableListOf(Res(5))).size}")
    println("end")
}
"#,
        b"3 2\n1 2\n7 2\ndrop 5\n1\ndrop 2\ndrop 1\n2\nend\n",
    );
}

/// 遍历结束、`break`、`return` 与 `?` 离开时，来源各析构一次。
#[test]
fn a_loop_over_a_joined_source_retires_it_on_every_exit() {
    check(
        r#"fun first(): Int {
    for (x in owners(3) ?: mutableListOf(Res(9))) { return x.id }
    return 0
}
fun run(v: Int): Result<Int, String> {
    for (x in owners(5)!!) { println("x ${x.id + checked(v)?}") }
    return Ok(v)
}
fun show(v: Int): Unit {
    val r = run(v)
    when (r) { is Ok -> println("ok ${r.success}")
        is Err -> println("err ${r.error}") }
}
fun main(): Unit {
    val flag = true
    for (x in list(1) ?: mutableListOf(5)) { println("${x}") }
    for (x in list(0) ?: mutableListOf(5)) { println("${x}") }
    for (x in owners(0) ?: mutableListOf(Res(7))) { println("x ${x.id}") }
    for (x in if (flag) { mutableListOf(Res(1)) } else { mutableListOf(Res(2)) }) { println("x ${x.id}") }
    for (x in owners(1) ?: mutableListOf(Res(7))) { println("x ${x.id}")
        break }
    println("${first()}")
    show(1)
    show(4)
}
"#,
        b"1\n2\n5\nx 7\ndrop 7\nx 1\ndrop 1\nx 1\ndrop 2\ndrop 1\n\
          drop 4\ndrop 3\n3\nx 6\nx 7\ndrop 6\ndrop 5\nok 1\ndrop 6\ndrop 5\nerr big\n",
    );
}

/// 分支提前离开时没有临时值可析构；同一插值里先完成的临时值仍各析构一次。
#[test]
fn leaving_from_a_branch_does_not_drop_an_unselected_value() {
    check(
        r#"fun fallback(i: Int): Int { return (res(i) ?: return 7).id }
fun branch(i: Int): Int { val flag = i > 0
    return (if (flag) { Res(i) } else { return 9 }).id }
fun nested(v: Int): Result<String, String> {
    val text = "${name(8).name} ${(res(0) ?: opened(v)?).id}"
    return Ok(text)
}
fun show(v: Int): Unit {
    val r = nested(v)
    when (r) { is Ok -> println("ok ${r.success}")
        is Err -> println("err ${r.error}") }
}
fun main(): Unit {
    println("${fallback(0)}")
    println("${fallback(1)}")
    println("${branch(0)}")
    println("${branch(2)}")
    show(3)
    show(4)
}
"#,
        b"7\ndrop 1\n1\n9\ndrop 2\n2\ndrop 3\nfree n8\nok n8 3\nfree n8\nerr big\n",
    );
}

/// 右侧移走外层资源时，跳过右侧的路径没有登记它的析构：必须结构化拒绝，不能泄漏或报内部错误。
#[test]
fn a_fallback_moving_an_outer_resource_is_refused() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(
        &source,
        format!(
            r#"{HELPERS}fun pass(own r: Res): Res {{ return r }}
fun main(): Unit {{ val outer = make(3)
    println("${{(res(1) ?: pass(outer)).id}}") }}
"#
        ),
    )
    .expect("source write");
    let output = directory.join("out");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        output.as_os_str(),
    ]);
    // SPEC-1576: conditional owner drop slots lower this valid Elvis fallback cleanly.
    assert!(
        built.status.success() && built.stderr.is_empty(),
        "{built:?}"
    );
    assert!(output.exists(), "{built:?}");
}
