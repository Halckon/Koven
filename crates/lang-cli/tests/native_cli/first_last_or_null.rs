//! SPEC-1398：`firstOrNull` / `lastOrNull` 在三种顺序容器与 `View` 上复制首尾元素，空时返回 null。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

/// 四种 receiver 的非空与空两侧，结果直接接 `?:`。
#[test]
fn every_receiver_returns_the_end_element_or_null() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun ends(v: View<Int>): Unit { println("${v.firstOrNull() ?: -7} ${v.lastOrNull() ?: -8}") }
fun main(): Unit {
    val a = arrayOf(1, 2, 3)
    val l = listOf(4, 5)
    val m = mutableListOf(6, 7, 8)
    println("${a.firstOrNull() ?: -1} ${a.lastOrNull() ?: -1}")
    println("${l.firstOrNull() ?: -1} ${l.lastOrNull() ?: -1}")
    println("${m.firstOrNull() ?: -1} ${m.lastOrNull() ?: -1}")
    ends(l.drop(1))
    val ea: Array<Int> = arrayOf()
    val el: List<Int> = listOf()
    val em: MutableList<Int> = mutableListOf()
    println("${ea.firstOrNull() ?: -1} ${ea.lastOrNull() ?: -2}")
    println("${el.firstOrNull() ?: -3} ${el.lastOrNull() ?: -4}")
    println("${em.firstOrNull() ?: -5} ${em.lastOrNull() ?: -6}")
    ends(l.drop(9))
}
"#,
        b"1 3\n4 5\n6 8\n5 5\n-1 -2\n-3 -4\n-5 -6\n-7 -8\n",
    );
}

/// 可空元素仍是 `U?`；值类、枚举与其他标量按值复制。
#[test]
fn copyable_element_kinds_are_copied() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
value class P(val x: Int, val y: Int)
enum class E { A, B(n: Int) }
fun head(v: View<P>): Unit {
    val q = v.firstOrNull()
    if (q != null) { println("${q.x}") }
}
fun main(): Unit {
    val xs: List<Int?> = listOf(null, 5)
    println("${xs.firstOrNull() ?: -1} ${xs.lastOrNull() ?: -1}")
    val ps = listOf(P(1, 2), P(3, 4))
    val p = ps.lastOrNull() ?: P(0, 0)
    println("${p.x} ${p.y}")
    head(ps.drop(1))
    val e = arrayOf(E.A, E.B(3)).lastOrNull()
    if (e != null && e is E.B) { println("${e.n}") }
    println("${listOf(1.5, 2.5).lastOrNull() ?: 0.0} ${listOf('a').firstOrNull() ?: 'z'}")
}
"#,
        b"-1 5\n3 4\n3\n3\n2.5 a\n",
    );
}

/// 参数、`inout`、对象字段与临时容器 receiver；receiver 只求值一次并在取值后释放。
#[test]
fn receivers_are_borrowed_once() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
class Res(val n: Int) { deinit() { println("~${this.n}") } }
class Bag(val xs: List<Int>, val tag: Res)
fun make(n: Int): List<Int> { println("make"); return listOf(n, n + 1) }
fun push(inout xs: MutableList<Int>): Int? { xs.add(9); return xs.lastOrNull() }
fun tail(v: View<Int>): Int { return v.lastOrNull() ?: 0 }
fun main(): Unit {
    println("${make(1).lastOrNull() ?: 0}")
    var m = mutableListOf(1)
    println("${push(&m) ?: 0} ${m.size}")
    val l = listOf(3, 4)
    println("${tail(l.drop(0))}")
    val bag = Bag(listOf(7), Res(1))
    println("${bag.xs.firstOrNull() ?: 0} ${bag.xs.lastOrNull() ?: 0}")
    if (l.firstOrNull() == null) { println("nil") } else { println("some") }
    val none: List<Int> = listOf()
    println("${none.firstOrNull() ?: l.lastOrNull() ?: 0}")
    println("end")
}
"#,
        b"make\n2\n9 2\n4\n7 7\nsome\n4\nend\n~1\n",
    );
}

/// 非 Copyable 元素与 getOrNull 报同一诊断；不接受谓词、实参或类型实参。
#[test]
fn move_only_elements_and_arguments_are_rejected() {
    let directory = TestDirectory::create();
    let source = directory.join("boundary.ko");
    for (body, expected) in [
        ("val xs = listOf(\"a\"); val a = xs.getOrNull(0)", "L0136"),
        ("val xs = listOf(\"a\"); val a = xs.firstOrNull()", "L0136"),
        (
            "val xs = mutableListOf(\"a\"); val a = xs.lastOrNull()",
            "L0136",
        ),
        (
            "val xs = listOf(\"a\"); borrow val v = xs.drop(0); val a = v.lastOrNull()",
            "L0136",
        ),
        ("val xs = listOf(1); val a = xs.firstOrNull(0)", "L0121"),
        (
            "val xs = listOf(1); val a = xs.firstOrNull { it > 1 }",
            "L0121",
        ),
        ("val xs = listOf(1); val a = xs.lastOrNull", "L0130"),
    ] {
        fs::write(
            &source,
            format!("import koven.algorithms.*\nfun main(): Unit {{ {body} }}\n"),
        )
        .unwrap();
        let output = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(1), "{body}\n{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{body}\n{output:?}"
        );
    }
}
