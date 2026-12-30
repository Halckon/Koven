use super::assert_both_native_entries;

#[test]
fn inout_string_shared_reads_run_natively() {
    assert_both_native_entries(
        r#"fun inspect_inout(inout s: String): Unit {
    println(s)
    println("${s.length}")
}

fun clone_inout(inout s: String): String = s.clone()

fun lookup_inout(m: Map<String, Int>, inout k: String): Int {
    val has = m.contains(k)
    val got = m[k] ?: 0
    return if (has) got else -1
}

fun remove_inout(inout m: MutableMap<String, Int>, inout k: String): Int {
    return m.remove(k) ?: -1
}

fun main(): Unit {
    var s = "fallback"
    inspect_inout(&s)
    println(clone_inout(&s))

    var k = "alpha"
    val m = mapOf(Pair("alpha", 42))
    println("${lookup_inout(m, &k)}")

    var mm = mutableMapOf(Pair("alpha", 7), Pair("beta", 9))
    println("${remove_inout(&mm, &k)}")
    println("${remove_inout(&mm, &k)}")
}
"#,
        b"fallback\n8\nfallback\n42\n7\n-1\n",
    );
}
