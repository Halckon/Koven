use super::assert_runs;

#[test]
fn string_extension_on_indexed_field_reads_once_and_releases_the_parent() {
    assert_runs(
        r#"import koven.text.*
class Job(val body: String) {
    deinit() { println("drop") }
}
fun index(): Int {
    println("index")
    return 0
}
fun main(): Unit {
    val jobs = listOf(Job("ok"))
    val length = jobs[index()].body.byteLength()
    println("${length}")
}"#,
        b"index\n2\ndrop\n",
    );
}
