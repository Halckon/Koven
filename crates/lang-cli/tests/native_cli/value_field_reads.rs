//! SPEC-1370：值类字段与混合字段链的就地读取。
use super::assert_both_native_entries;

/// `Char`、浮点与整数字段走同一条投影路径，插值里直接读取与先绑定局部等价。
#[test]
fn value_class_scalar_fields_interpolate_directly() {
    assert_both_native_entries(
        r#"value class K(val c: Char, val n: Int)
value class P(val k: K, val d: Double, val c: Char)
value class M(val s: String, val c: Char, val d: Double, val f: Float)
fun show(k: K, p: P, m: M): Unit {
    println("${k.c}${k.n}${p.k.c}${p.c}${p.d}")
    println("${m.c}${m.d}${m.f}")
}
fun code(k: K): Char = k.c
fun main() {
    val p = P(K('x', 3), 1.5, 'q')
    val m = M("s", 'z', 2.5, 0.5f)
    println("${p.k.c}${p.c}${m.c}${m.d}${m.f}")
    show(p.k, p, m)
    println("${code(p.k)}")
    if (p.c == 'q') { println("eq") }
}
"#,
        b"xqz2.50.5\nx3xq1.5\nz2.50.5\nx\neq\n",
    );
}

/// 普通类里的值类字段：逐层借用后只复制叶子，所有者在作用域末尾恰好析构一次。
#[test]
fn class_owned_value_class_chain_reads_the_leaf_once() {
    assert_both_native_entries(
        r#"value class K(val c: Char, val n: Int, val o: Int?)
class H(val k: K, val name: String) { deinit() { println("drop ${this.name}") } }
class W(val h: H)
fun sum(w: W): Int = w.h.k.n + w.h.k.n
fun main() {
    val w = W(H(K('a', 4, 9), "w"))
    println("${w.h.k.c}${w.h.k.n}${sum(w)}")
    val o = w.h.k.o
    println("${o ?: -1}")
    println("end")
}
"#,
        b"a48\n9\nend\ndrop w\n",
    );
}
