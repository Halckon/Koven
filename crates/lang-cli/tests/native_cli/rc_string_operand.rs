//! SPEC-0908：经 `Rc.value` 读取的 String 字段作为 `+` 操作数（V1 验收程序 dag_refcount）。
//! Rc 载荷是共享托管而非 owned place：拼接期间的共享借用落在命名 Rc 句柄上，
//! 因此在右操作数完成前移动或替换该句柄必须是前端 L0135，而不是运行期悬垂读取。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

#[test]
fn rc_payload_string_fields_concatenate_and_drop_once() {
    assert_both_native_entries(
        r#"
class Trace(val id: Int, val name: String) {
    deinit() { println("drop #${this.id} " + this.name) }
}
value class Shared(val res: Trace)
class Edge(val tag: String, val target: Rc<Shared>) {
    fun describe(): String = this.tag + " -> " + this.target.value.res.name
}
fun label(item: Rc<Shared>): String = "[" + item.value.res.name + "]"
fun main(): Unit {
    val root = Rc(Shared(Trace(1, "root")))
    val left = Edge("L", root.share())
    println(left.describe())
    println(label(root) + root.value.res.name)
    println("leaving")
}
"#,
        b"L -> root\n[root]root\nleaving\ndrop #1 root\n",
    );
}

/// 左操作数的共享读取跨越右操作数求值；期间移动或替换 Rc 句柄都与该借用冲突。
#[test]
fn rc_payload_operand_rejects_handle_move_or_replacement_before_the_read() {
    for body in [
        "fun eat(own r: Rc<Data>): String = \"e\"\nfun main(): Unit { val root = Rc(Data(\"n\")); println(root.value.name + eat(root)) }",
        "fun swap(inout r: Rc<Data>): String { r = Rc(Data(\"m\")); return \"s\" }\nfun main(): Unit { var root = Rc(Data(\"n\")); println(root.value.name + swap(&root)) }",
        "fun main(): Unit { var root = Rc(Data(\"n\")); println(root.value.name + { root = Rc(Data(\"m\")); \"z\" }()) }",
    ] {
        let directory = TestDirectory::create();
        let source = directory.join("main.ko");
        fs::write(&source, format!("class Data(val name: String)\n{body}\n")).unwrap();
        let output = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("L0135"),
            "{output:?}"
        );
    }
}
