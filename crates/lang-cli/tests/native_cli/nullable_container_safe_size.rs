use super::assert_both_native_entries;

#[test]
fn nullable_container_and_map_safe_size() {
    let source = r#"
fun nonNullListSize(xs: List<Int>): Int = xs?.size ?: -1

fun main() {
    val xs = listOf(1, 2, 3)
    val ms = mutableListOf(4, 5)
    val arr = arrayOf(6, 7, 8, 9)
    val m = mapOf(Pair("k", 1))
    var mm = mutableMapOf<String, Int>()
    mm["x"] = 10
    mm["y"] = 20

    val l1: List<Int>? = xs
    val l2: List<Int>? = null
    val ml1: MutableList<Int>? = ms
    val ml2: MutableList<Int>? = null
    val a1: Array<Int>? = arr
    val a2: Array<Int>? = null
    val m1: Map<String, Int>? = m
    val m2: Map<String, Int>? = null
    val mm1: MutableMap<String, Int>? = mm
    val mm2: MutableMap<String, Int>? = null

    println("${l1?.size ?: -1}")
    println("${l2?.size ?: -1}")
    println("${ml1?.size ?: -1}")
    println("${ml2?.size ?: -1}")
    println("${a1?.size ?: -1}")
    println("${a2?.size ?: -1}")
    println("${m1?.size ?: -1}")
    println("${m2?.size ?: -1}")
    println("${mm1?.size ?: -1}")
    println("${mm2?.size ?: -1}")
    println("${nonNullListSize(listOf(10, 20, 30))}")
}
"#;
    assert_both_native_entries(source, b"3\n-1\n2\n-1\n4\n-1\n1\n-1\n2\n-1\n3\n");
}

#[test]
fn nullable_container_and_map_local_safe_size() {
    let source = r#"
fun localSafeSizes(flag: Boolean): Int {
    val xs: List<Int>? = if (flag) listOf(10, 20, 30) else null
    val m: Map<String, Int>? = if (flag) mapOf(Pair("a", 1), Pair("b", 2)) else null
    return (xs?.size ?: 0) + (m?.size ?: 0)
}

fun main() {
    println("${localSafeSizes(true)}")
    println("${localSafeSizes(false)}")
}
"#;
    assert_both_native_entries(source, b"5\n0\n");
}
