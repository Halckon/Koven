//! SPEC-0952：多层成员路径字段赋值 `a.b.c = v` 在单文件与 project（`package app`）双入口原生运行。
//!
//! 覆盖具名局部 `var`、`inout` 参数与 `inout` 方法 receiver（显式 `this` 与隐式 `this`）三种根，
//! 标量与 String 叶字段，以及带 `deinit` 的类叶字段以观察旧值恰好析构一次的时机。
use super::*;

/// 单文件 `run` 与 project `run --entry app.main` 均以 0 退出，stdout 逐字节相等且 stderr 为空。
fn assert_single_and_project(program: &str, stdout: &[u8]) {
    let directory = TestDirectory::create();
    let single = directory.join("single.ko");
    fs::write(&single, program).expect("single source write");
    fs::create_dir_all(directory.join("src/app")).expect("project source root");
    fs::write(
        directory.join("src/app/Main.ko"),
        format!("package app\n{program}"),
    )
    .expect("project source write");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"nested-field\"\nsource-roots = [\"src\"]\n",
    )
    .expect("project manifest write");
    let outputs = [
        run([OsStr::new("run"), single.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ];
    for output in outputs {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout, stdout, "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

const LAYOUT: &str = r#"class Leaf(var n: Int, var s: String)
class Mid(var leaf: Leaf, var k: Int)
"#;

/// 具名局部 `var` 根：两层与三层路径的标量、String 叶字段替换后，读回新值。
#[test]
fn nested_field_assignment_replaces_leaves_through_a_local_var() {
    assert_single_and_project(
        &format!(
            r#"{LAYOUT}class Top(var mid: Mid)
fun main(): Unit {{
    var o = Top(Mid(Leaf(1, "a"), 2))
    o.mid.k = 20
    o.mid.leaf.n = 10
    o.mid.leaf.s = "b" + "c"
    o.mid.leaf.s = "d"
    if (o.mid.k == 20) {{ println("k") }}
    if (o.mid.leaf.n == 10) {{ println("n") }}
    if (o.mid.leaf.s == "d") {{ println("s") }}
}}
"#
        ),
        b"k\nn\ns\n",
    );
}

/// `inout` 参数根：被调方写穿两层与三层路径，调用方读回新值。
#[test]
fn nested_field_assignment_writes_through_an_inout_parameter() {
    assert_single_and_project(
        &format!(
            r#"{LAYOUT}class Top(var mid: Mid)
fun set(inout t: Top): Unit {{
    t.mid.k = 7
    t.mid.leaf.n = 8
    t.mid.leaf.s = "p" + "q"
}}
fun main(): Unit {{
    var o = Top(Mid(Leaf(1, "a"), 2))
    set(&o)
    if (o.mid.k == 7) {{ println("k") }}
    if (o.mid.leaf.n == 8) {{ println("n") }}
    if (o.mid.leaf.s == "pq") {{ println("s") }}
}}
"#
        ),
        b"k\nn\ns\n",
    );
}

/// `inout` 方法 receiver 根：显式 `this.mid...` 与隐式 `mid...` 两种写法。
#[test]
fn nested_field_assignment_writes_through_an_inout_receiver() {
    assert_single_and_project(
        &format!(
            r#"{LAYOUT}class Top(var mid: Mid) {{
    inout fun bump(): Unit {{
        this.mid.k = 9
        mid.leaf.n = 3
        this.mid.leaf.s = "x"
        mid.leaf.s = "y" + "z"
    }}
}}
fun main(): Unit {{
    var o = Top(Mid(Leaf(1, "a"), 2))
    o.bump()
    if (o.mid.k == 9) {{ println("k") }}
    if (o.mid.leaf.n == 3) {{ println("n") }}
    if (o.mid.leaf.s == "yz") {{ println("s") }}
}}
"#
        ),
        b"k\nn\ns\n",
    );
}

/// 带 `deinit` 的类叶字段：旧值在替换处恰好析构一次，新值随 owner 在作用域结束时析构一次。
#[test]
fn nested_field_assignment_drops_the_replaced_leaf_exactly_once() {
    assert_single_and_project(
        r#"class Tag(val id: Int) { deinit() { println("drop ${this.id}") } }
class In(var t: Tag)
class Out(var inner: In)
fun reset(inout o: Out): Unit { o.inner.t = Tag(3) }
fun main(): Unit {
    var o = Out(In(Tag(1)))
    o.inner.t = Tag(2)
    println("local")
    reset(&o)
    println("end")
}
"#,
        b"drop 1\nlocal\ndrop 2\nend\ndrop 3\n",
    );
}
