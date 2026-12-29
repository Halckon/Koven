//! SPEC-1361：普通闭包以共享借用捕获当前接收者（`this` 或无前缀字段）。
//! 每例经单文件与项目两个入口构建运行，逐字节断言输出。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

/// 无前缀字段、`this.field` 与 `this.method()` 都归为同一个接收者捕获。
#[test]
fn callback_reads_fields_and_methods_of_the_current_receiver() {
    assert_both_native_entries(
        r#"fun apply(f: (Int) -> Int, x: Int): Int = f(x)
fun label(f: (Int) -> String): String = f(1)
class Scale(val factor: Int, val name: String) {
    fun offset(): Int = factor + 1
    fun plain(x: Int): Int = apply({ n -> n * factor }, x)
    fun explicit(x: Int): Int = apply({ n -> n * this.factor + this.offset() }, x)
    fun mixed(x: Int): Int { val extra = 5; return apply({ n -> n * factor + extra + x }, x) }
    fun title(): String = label { n -> "${name}${n}" }
}
fun main() {
    val scale = Scale(3, "s")
    println("${scale.plain(2)} ${scale.explicit(2)} ${scale.mixed(2)} ${scale.title()}")
    println("${scale.factor}")
}
"#,
        b"6 10 13 s1\n3\n",
    );
}

/// 标准算法回调读取接收者字段；`value class` 与泛型类接收者同样适用。
#[test]
fn collection_callbacks_read_the_receiver() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
value class Limit(val max: Int) {
    fun over(xs: List<Int>): Int = xs.count { x -> x > max }
}
class Named<T>(val item: T, val weight: Int) {
    fun weigh(xs: List<Int>): Int = xs.fold(0) { acc, x -> acc + x * weight }
}
class Team(val bonus: Int, val ages: List<Int>) {
    fun total(): Int = ages.fold(0) { acc, age -> acc + age + bonus }
    fun raised(): Int { val next = ages.map { age -> age + bonus }; return next[1] }
}
fun main() {
    val xs = listOf(1, 5, 9)
    val team = Team(10, listOf(20, 30))
    println("${Limit(4).over(xs)} ${Named<String>("n", 2).weigh(xs)}")
    println("${team.total()} ${team.raised()} ${team.ages.size}")
}
"#,
        b"2 30\n70 40 2\n",
    );
}

/// 捕获接收者不接管其清理：接收者在调用方最后一次使用后析构一次，参数先于回调求值。
#[test]
fn receiver_capture_keeps_caller_cleanup_and_argument_order() {
    assert_both_native_entries(
        r#"fun twice(x: Int, f: (Int) -> Int): Int = f(x) + f(x + 1)
fun trace(x: Int): Int { println("arg ${x}"); return x }
class Token(val id: Int) {
    fun run(): Int = twice(trace(1), { n -> trace(n * id) })
    deinit() { println("drop ${id}") }
}
fun main() {
    val token = Token(7)
    println("sum ${token.run()}")
    println("after ${token.id}")
}
"#,
        b"arg 1\narg 7\narg 14\nsum 21\nafter 7\ndrop 7\n",
    );
}

/// `inout fun` 内的回调以共享借用捕获 `this`，回调结束后仍可改写字段（SPEC-1569）。
#[test]
fn an_exclusive_receiver_is_lent_to_a_callback() {
    assert_both_native_entries(
        r#"fun apply(f: (Int) -> Int): Int = f(1)
class Scale(var factor: Int) {
    inout fun grow(): Int { factor = factor + 1; val r = apply({ n -> n * factor }); factor = 9; return r }
}
fun main() { var scale = Scale(3); println("${scale.grow()} ${scale.factor}") }
"#,
        b"4 9\n",
    );
}

/// 拒绝边界：`move` 闭包不得捕获 `this`（L0138）；`own` 接收者的捕获仍未实现。
#[test]
fn owned_receiver_captures_stay_rejected() {
    for (source_text, code, diagnostic) in [
        (
            r#"class Scale(val factor: Int) { fun make(): (Int) -> Int = move { n -> n * factor } }
fun main() { val f = Scale(3).make(); println("${f(2)}") }
"#,
            1,
            "error[L0138]",
        ),
        (
            r#"fun apply(f: (Int) -> Int): Int = f(1)
class Scale(val factor: Int) { own fun finish(): Int = apply({ n -> n * factor }) }
fun main() { println("${Scale(3).finish()}") }
"#,
            2,
            "UnsupportedNode",
        ),
    ] {
        let directory = TestDirectory::create();
        let source = directory.join("main.ko");
        fs::write(&source, source_text).expect("source write");
        let output = directory.join("out");
        let built = run([
            OsStr::new("build"),
            source.as_os_str(),
            OsStr::new("-o"),
            output.as_os_str(),
        ]);
        assert_eq!(built.status.code(), Some(code), "{built:?}");
        let stderr = String::from_utf8_lossy(&built.stderr);
        assert!(stderr.contains(diagnostic), "{built:?}");
        assert!(!output.exists(), "{built:?}");
    }
}
