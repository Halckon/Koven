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
