//! SPEC-1366：直接读取调用结果的字段；临时父对象读完即析构一次。
use super::assert_both_native_entries;

const HELPERS: &str = r#"class Res(val id: Int) {
    deinit() { println("drop ${this.id}") }
}
class Node(val item: Res)
class Tree(val node: Node)
value class Tagged(val item: Res, val n: Int)
value class Text(val s: String, val n: Int)
class Maker(val base: Int) {
    fun res(i: Int): Res = Res(this.base + i)
    fun node(i: Int): Node = Node(Res(this.base + i))
    fun tree(i: Int): Tree = Tree(Node(Res(this.base + i)))
    fun tagged(i: Int): Tagged = Tagged(Res(this.base + i), i)
    fun first(): Int = this.res(1).id
}
object Factory {
    fun res(i: Int): Res = Res(i)
}
fun res(i: Int): Res = Res(i)
fun node(i: Int): Node = Node(Res(i))
fun text(i: Int): Text = Text("a" + "b", i)
fun number(value: Int): Int? { if (value > 0) { return value }
    return null }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 成员方法、`object` 方法与临时接收者的结果和自由函数一样可以直接读字段。
#[test]
fn method_results_expose_their_fields_and_drop_once() {
    check(
        r#"fun main(): Unit {
    val m = Maker(10)
    val a = m.res(1).id
    println("a ${a}")
    val b = (m.res(2)).id + Factory.res(3).id
    println("b ${b}")
    println("${Maker(20).first()}")
    if (m.res(4).id == 14 && m.res(5).id > 14) { println("both") }
    var i = 0
    while (m.res(i).id < 11) { i += 1 }
    println("i ${i}")
}
"#,
        b"drop 11\na 11\ndrop 12\ndrop 3\nb 15\ndrop 21\n21\ndrop 14\ndrop 15\nboth\ndrop 10\ndrop 11\ni 1\n",
    );
}

/// 多级读取只析构最外层临时父对象；括号不改变清理目标。
#[test]
fn nested_field_reads_drop_the_whole_temporary_parent() {
    check(
        r#"fun main(): Unit {
    val m = Maker(10)
    val a = node(1).item.id
    println("a ${a}")
    val b = ((m.tree(2)).node.item).id
    println("b ${b}")
    val c = Node(Res(3)).item.id
    println("c ${c}")
}
"#,
        b"drop 1\na 1\ndrop 12\nb 12\ndrop 3\nc 3\n",
    );
}

/// 含不可复制字段的值类临时值按字段链借用，不整体复制。
#[test]
fn move_only_value_class_results_expose_scalar_fields() {
    check(
        r#"fun main(): Unit {
    val m = Maker(10)
    val a = m.tagged(1).n
    println("a ${a}")
    val b = m.tagged(2).item.id
    println("b ${b}")
    println("${text(3).n} ${text(4).s}")
}
"#,
        b"drop 11\na 1\ndrop 12\nb 12\n3 ab\n",
    );
}

/// 可复制字段可按值交给 `own` 形参、构造、容器和赋值；后续实参提前退出也只析构一次。
#[test]
fn temporary_fields_are_delivered_by_value() {
    check(
        r#"class Box2(val n: Int?)
fun add(own a: Int, own b: Int): Int = a + b
fun early(value: Int): Int { return add(res(1).id, number(value) ?: return 0) }
fun inside(value: Int): Int { return res(number(value) ?: return 0).id }
fun main(): Unit {
    println("${add(node(1).item.id, res(2).id)}")
    val box = Box2(res(3).id)
    println("${box.n ?: 0}")
    var xs = mutableListOf(0)
    xs.add(res(4).id)
    xs[0] = res(5).id
    println("${xs[0]} ${xs[1]}")
    val some: Int? = node(6).item.id
    println("${some ?: 0}")
    println("${early(7)} ${early(0)} ${inside(8)} ${inside(0)}")
}
"#,
        b"drop 1\ndrop 2\n3\ndrop 3\n3\ndrop 4\ndrop 5\n5 4\ndrop 6\n6\ndrop 1\ndrop 1\ndrop 8\n8 0 8 0\n",
    );
}

// Exact V1-1498 originals shared with the canonical SSA source observer.
// The named value-class control remains independent of the ordinary class fix.
#[test]
fn temporary_long_field_display_originals_build_and_run_in_both_entries() {
    for text in [
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph/v1_constructor_chain/constructor-chain.ko.in"
        )),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph/v1_constructor_chain/value-chain.ko.in"
        )),
    ] {
        check_long_field_display_original(text);
    }
}

#[test]
fn factory_long_field_display_exact_original_in_both_entries() {
    check_long_field_display_original(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph/v1_constructor_chain/factory-chain.ko.in"
    )));
}

fn check_long_field_display_original(text: &str) {
    use super::{TestDirectory, run};
    use std::{ffi::OsStr, fs, process::Command};
    let directory = TestDirectory::create();
    let single = directory.join("main.ko");
    fs::write(&single, text).unwrap();
    let project_source = directory.join("src/app/Main.ko");
    fs::create_dir_all(project_source.parent().unwrap()).unwrap();
    fs::write(&project_source, format!("package app\n{text}")).unwrap();
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        r#"schema = "koven.project"
version = 1
[project]
language-version = "1"
name = "constructor-display"
source-roots = ["src"]
"#,
    )
    .unwrap();
    let checked = run([OsStr::new("check"), single.as_os_str()]);
    assert_eq!(checked.status.code(), Some(0), "{checked:?}");
    let checked = run([
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    assert_eq!(checked.status.code(), Some(0), "{checked:?}");
    let single_exe = directory.join("single-exe");
    let built = run([
        OsStr::new("build"),
        single.as_os_str(),
        OsStr::new("-o"),
        single_exe.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    let project_exe = directory.join("project-exe");
    let built = run([
        OsStr::new("build"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
        OsStr::new("-o"),
        project_exe.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    for exe in [single_exe, project_exe] {
        let output = Command::new(exe).output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout, b"3\n", "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}
