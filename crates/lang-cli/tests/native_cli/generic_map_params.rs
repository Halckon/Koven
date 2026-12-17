//! E3 对账：泛型 `Map<K, V>`／`MutableMap<K, V>` 形参与返回值（实例规划直接替换键值类型实参）。
//! 每例经单文件与项目两个入口构建运行，逐字节断言输出与析构顺序。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

/// `koven.algorithms` 的 Map 成员 `isEmpty`／`isNotEmpty`／`containsKey`／`forEach`（真实标准库导入）。
#[test]
fn map_algorithm_members_run_on_map_and_mutable_map() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main() {
    var m = mutableMapOf<String, Int>()
    println("${m.isEmpty()} ${m.isNotEmpty()}")
    m.put("a", 1)
    m.put("b", 2)
    val frozen: Map<String, Int> = mapOf("x" to 1)
    println("${m.isEmpty()} ${m.isNotEmpty()} ${m.containsKey("a")} ${m.containsKey("z")} ${frozen.containsKey("x")}")
    m.forEach { k, v -> println("${k}=${v}") }
}
"#,
        b"true false\nfalse true true false true\na=1\nb=2\n",
    );
}

/// 用户泛型函数：返回 `Map<K, V>`、以 `Pair<K, V>` 构造 `MutableMap<K, V>`、读取 `Map<K, V>` 形参；
/// MoveOnly 值在重复键替换时析构一次，其余在 Map 结束时各析构一次。
#[test]
fn user_generic_map_functions_construct_and_read_maps() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
class Res(val id: Int) { deinit() { println("drop ${id}") } }
fun <K : Hashable, V> single(own k: K, own v: V): Map<K, V> = mapOf(k to v)
fun <K : Hashable, V> merge(own a: Pair<K, V>, own b: Pair<K, V>): MutableMap<K, V> = mutableMapOf(a, b)
fun <K : Hashable, V> count(table: Map<K, V>): Int = table.size
fun main(): Unit {
    val s = single("a", Res(1))
    println("single ${count(s)}")
    var t = merge("x" to Res(2), "x" to Res(3))
    println("merged ${t.size}")
    t.put("y", Res(4))
    t.forEach { k, r -> println("${k}->${r.id}") }
    println("${t.isEmpty()} ${t.isNotEmpty()} ${t.containsKey("y")} ${t.containsKey("z")}")
    val frozen: Map<String, Int> = mapOf("p" to 1)
    println("${frozen.containsKey("p")} ${frozen.isEmpty()}")
    println("end")
}
"#,
        b"single 1\ndrop 2\nmerged 1\nx->3\ny->4\nfalse true true false\ntrue false\nend\ndrop 4\ndrop 3\ndrop 1\n",
    );
}

/// 拒绝对照：值类型实参本身是模板容器（`Map<K, List<V>>`）不属于直接替换，仍结构化拒绝。
#[test]
fn nested_template_map_value_stays_structurally_rejected() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(
        &source,
        r#"fun <K : Hashable, V> nested(table: Map<K, List<V>>): Int = table.size
fun main(): Unit {
    val lists = mapOf("a" to listOf(1, 2))
    println("${nested(lists)}")
}
"#,
    )
    .expect("source write");
    let output = directory.join("out");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        output.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(2), "{built:?}");
    let stderr = String::from_utf8_lossy(&built.stderr);
    assert!(stderr.contains("UnsupportedNode"), "{built:?}");
    assert!(!stderr.contains("InvalidModel"), "{built:?}");
}
