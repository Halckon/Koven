use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

#[test]
fn original_q03_function_reference_runs_in_both_entries() {
    assert_both_native_entries(
        include_str!("../../../../conformance/probes/q03_fn_ref.ko"),
        b"fnref\n",
    );
}

#[test]
fn function_reference_reuses_the_borrowed_callable_view() {
    let source = r#"
fun isHigh(value: Int): Boolean = value >= 20
fun countBy(items: MutableList<Int>, predicate: (Int) -> Boolean): Int {
    var count = 0
    for (item in items) {
        if (predicate(item)) { count = count + 1 }
    }
    return count
}
fun main(): Unit {
    val values = mutableListOf(5, 15, 25, 35)
    if (countBy(values, (::isHigh)) != 2) { error("incorrect callable view") }
    println("fn-ref >=20: 2")
}
"#;
    assert_both_native_entries(source, b"fn-ref >=20: 2\n");
}

#[test]
fn function_reference_borrows_the_list_field_of_a_generic_local_owner() {
    let source = r#"
class Bucket<T>(val label: String, var values: MutableList<T>)

fun isHigh(x: Int): Boolean = x >= 20

fun countBy(items: MutableList<Int>, pred: (Int) -> Boolean): Int {
    var n = 0
    for (x in items) {
        if (pred(x)) { n = n + 1 }
    }
    return n
}

fun main(): Unit {
    val bucket = Bucket<Int>("latency", mutableListOf(5, 15, 25, 35))
    println("fn-ref >=20: ${countBy(bucket.values, ::isHigh)}")
    println("remaining values: ${bucket.values.size}")
}
"#;
    assert_both_native_entries(source, b"fn-ref >=20: 2\nremaining values: 4\n");
}

#[test]
fn function_reference_keeps_unsupported_targets_deferred() {
    let cases = [
        (
            "overload",
            "fun f(value: Int): Int = value\nfun f(value: Long): Long = value\n\
             fun main(): Unit { val callback: (Int) -> Int = ::f }",
        ),
        (
            "generic",
            "fun <T: Copyable> id(value: T): T = value\n\
             fun main(): Unit { val callback: (Int) -> Int = ::id }",
        ),
        (
            "bound-member",
            "class Holder(val number: Int) { fun read(): Int = this.number }\n\
             fun main(): Unit { val holder = Holder(1); val callback = holder::read }",
        ),
        (
            "borrow-return",
            "class Holder(val text: String)\n\
             fun pick(holder: Holder): borrow String from holder = holder.text\n\
             fun main(): Unit { val callback = ::pick }",
        ),
        (
            "shadowed",
            "fun f(value: Int): Int = value\n\
             fun main(): Unit { val f = 1; val callback = ::f }",
        ),
    ];
    for (name, source_text) in cases {
        let directory = TestDirectory::create();
        let source = directory.join("main.ko");
        fs::write(&source, source_text).unwrap();
        let result = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(result.status.code(), Some(1), "{name}: {result:?}");
        let diagnostic = String::from_utf8(result.stderr).unwrap();
        assert_eq!(
            diagnostic.matches("error[").count(),
            1,
            "{name}: {diagnostic}"
        );
        assert!(diagnostic.contains("error[L0165]"), "{name}: {diagnostic}");
    }
}

#[test]
fn function_reference_preserves_an_inout_parameter() {
    let source = r#"
fun update(inout value: Int): Unit { value = value + 1 }
fun main(): Unit {
    var value = 41
    val callback: (inout Int) -> Unit = ::update
    callback(&value)
    if (value != 42) { error("inout did not mutate caller") }
    println("inout")
}
"#;
    assert_both_native_entries(source, b"inout\n");
}

#[test]
fn function_reference_can_be_called_immediately() {
    let source = r#"
fun increment(value: Int): Int = value + 1
fun main(): Unit {
    if ((::increment)(41) != 42) { error("incorrect immediate call") }
    println("direct")
}
"#;
    assert_both_native_entries(source, b"direct\n");
}

#[test]
fn function_reference_can_be_returned_from_a_pointer_factory() {
    let source = r#"
fun increment(value: Int): Int = value + 1
fun factory(): (Int) -> Int = ::increment
fun main(): Unit {
    val callback = factory()
    if (callback(41) != 42) { error("incorrect factory return") }
    println("factory")
}
"#;
    assert_both_native_entries(source, b"factory\n");
}

#[test]
fn immediate_function_reference_is_retired_when_an_argument_returns() {
    let source = r#"
fun increment(value: Int): Int = value + 1
fun invoke(leave: Boolean): Int {
    return (::increment)(if (leave) { return 7 } else { 41 })
}
fun main(): Unit {
    if (invoke(true) != 7) { error("incorrect early return") }
    if (invoke(false) != 42) { error("incorrect invocation after argument evaluation") }
    println("argument return")
}
"#;
    assert_both_native_entries(source, b"argument return\n");
}
