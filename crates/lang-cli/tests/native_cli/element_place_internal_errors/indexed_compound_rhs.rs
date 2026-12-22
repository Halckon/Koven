use super::assert_both_native_entries;

#[test]
fn indexed_inout_compound_commits_only_on_normal_rhs_completion() {
    assert_both_native_entries(
        r#"fun pick(): Int { println("index"); return 0 }
fun update(inout xs: Array<Int>, stop: Boolean): Unit {
    xs[pick()] += if (stop) {
        println("return")
        return
    } else {
        println("rhs")
        3
    }
}
fun main(): Unit {
    var xs = arrayOf<Int>(7, 90)
    update(&xs, true)
    println("${xs[0]},${xs[1]}")
    update(&xs, false)
    println("${xs[0]},${xs[1]}")
}
"#,
        b"index\nreturn\n7,90\nindex\nrhs\n10,90\n",
    );
}
