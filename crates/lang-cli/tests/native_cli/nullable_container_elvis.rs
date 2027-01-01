//! SPEC-1403：非资源顺序容器（List/MutableList/Array）与 Map 的可空 owned Elvis 汇合。
use super::assert_both_native_entries;

#[test]
fn nullable_container_and_map_owned_elvis() {
    assert_both_native_entries(
        r#"
fun pickList(own xs: List<Int>?): List<Int> = xs ?: listOf(1, 2)
fun pickMap(own m: Map<String, Int>?): Map<String, Int> = m ?: mapOf("a" to 1)
fun pickLocalList(flag: Boolean): List<Int> {
    val xs: List<Int>? = if (flag) listOf(10, 20, 30) else null
    return xs ?: listOf(9)
}
fun pickLocalMap(flag: Boolean): Map<String, Int> {
    val m: Map<String, Int>? = if (flag) mapOf("x" to 1, "y" to 2) else null
    return m ?: mapOf("z" to 3)
}
fun maybeList(flag: Boolean): List<Int>? = if (flag) listOf(4, 5) else null
fun pickDiverge(flag: Boolean): Int {
    val xs = maybeList(flag) ?: return -1
    return xs.size
}
fun main(): Unit {
    val a = pickList(null)
    val b = pickList(listOf(7, 8, 9))
    val c = pickMap(null)
    val d = pickMap(mapOf("k1" to 1, "k2" to 2))
    val e = pickLocalList(false)
    val f = pickLocalList(true)
    val g = pickLocalMap(false)
    val h = pickLocalMap(true)
    println("${a.size}|${b.size}|${c.size}|${d.size}")
    println("${e.size}|${f.size}|${g.size}|${h.size}|${pickDiverge(false)}|${pickDiverge(true)}")
}
"#,
        b"2|3|1|2\n1|3|1|2|-1|2\n",
    );
}

#[test]
fn temporary_container_element_elvis_drops_resource_on_both_edges() {
    assert_both_native_entries(
        r#"
class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
fun mk(flag: Boolean): List<Int?> {
    println("mk ${if (flag) 1 else 0}")
    if (flag) { return listOf(10, 42, null) }
    return listOf(10, null, 30)
}
fun mkRes(flag: Boolean): Res? {
    println("mkRes ${if (flag) 1 else 0}")
    if (flag) { return Res(20) }
    return null
}
fun fallback(): Int {
    println("fallback")
    return 99
}
fun pick(flag: Boolean): Int {
    val v = mk(flag)[1] ?: fallback()
    return v
}
fun pickDiverge(flag: Boolean): Int {
    val v = mk(flag)[1] ?: return -1
    return v
}
fun pickRes(flag: Boolean): Int {
    val v = mkRes(flag)?.id ?: fallback()
    return v
}
fun main(): Unit {
    println("${pick(true)}")
    println("${pick(false)}")
    println("${pickDiverge(true)}")
    println("${pickDiverge(false)}")
    println("${pickRes(true)}")
    println("${pickRes(false)}")
}
"#,
        b"mk 1\n42\nmk 0\nfallback\n99\nmk 1\n42\nmk 0\n-1\nmkRes 1\ndrop 20\n20\nmkRes 0\nfallback\n99\n",
    );
}
