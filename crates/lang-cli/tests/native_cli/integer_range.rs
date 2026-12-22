//! SPEC-0328 ordinary numeric Range values; bounded successful source only.
use super::{OsStr, TestDirectory, fs, run};

#[test]
fn when_keeps_the_subject_and_range_lower_bound_across_selector_writes() {
    super::assert_both_native_entries(
        r#"fun next(inout i: Int): Int { i = 1; return 3 }
fun main() {
    var i = 0
    when (0) {
        in i..next(&i) -> println("in")
        else -> println("out")
    }
    i = 0
    when (i) {
        next(&i) -> println("three")
        0 -> println("zero")
        else -> println("other")
    }
    println("${i}")
}
"#,
        b"in\nzero\n1\n",
    );
}

#[test]
fn when_range_value_controls_match_and_exclude_the_upper_endpoint() {
    super::assert_both_native_entries(
        r#"fun probe(x: Int) {
    val bounds: IntRange = 1..<5
    if (x in bounds) { println("binary hit") } else { println("binary miss") }
    when (x) {
        in 1..<5 -> println("direct hit")
        else -> println("direct miss")
    }
}
fun main() { probe(1); probe(5) }
"#,
        b"binary hit\ndirect hit\nbinary miss\ndirect miss\n",
    );
}

#[test]
fn when_accepts_a_named_range_value() {
    super::assert_both_native_entries(
        r#"fun probe(x: Int) {
    val bounds: IntRange = 1..<5
    when (x) {
        in bounds -> println("hit")
        else -> println("miss")
    }
}
fun main() { probe(1); probe(5) }
"#,
        b"hit\nmiss\n",
    );
}

#[test]
fn when_accepts_a_range_parameter() {
    super::assert_both_native_entries(
        r#"fun probe(x: Int, bounds: IntRange) {
    when (x) {
        in bounds -> println("hit")
        else -> println("miss")
    }
}
fun main() { probe(1, 1..<5); probe(5, 1..<5) }
"#,
        b"hit\nmiss\n",
    );
}

#[test]
fn when_evaluates_a_range_factory_once_per_reached_selector() {
    super::assert_both_native_entries(
        r#"fun bounds(): IntRange { println("factory"); return 1..<5 }
fun probe(x: Int) {
    when (x) {
        !in bounds() -> println("miss")
        else -> println("hit")
    }
}
fun main() { probe(1); probe(5) }
"#,
        b"factory\nhit\nfactory\nmiss\n",
    );
}

#[test]
fn when_preserves_long_range_and_empty_range_membership() {
    super::assert_both_native_entries(
        r#"fun probe(x: Long, bounds: LongRange) {
    when (x) {
        !in bounds -> println("out")
        else -> println("in")
    }
}
fun main() {
    probe(1L, 1L..<5L)
    probe(5L, 1L..<5L)
    probe(3L, 3L..<3L)
    probe(3L, 5L..1L)
}
"#,
        b"in\nout\nout\nout\n",
    );
}

#[test]
fn when_range_factory_checks_nullable_subject_after_evaluating_reached_selector() {
    super::assert_both_native_entries(
        r#"fun bounds(): IntRange { println("factory"); return 1..<5 }
fun probe(x: Int?) {
    when (x) {
        in bounds() -> println("hit")
        null -> println("null after")
        else -> println("miss")
    }
    when (x) {
        null -> println("null before")
        in bounds() -> println("later hit")
        else -> println("later miss")
    }
    when (x) {
        !in bounds() -> println("outside")
        else -> println("inside")
    }
}
fun main() { probe(null); probe(1); probe(5) }
"#,
        b"factory\nnull after\nnull before\nfactory\noutside\nfactory\nhit\nfactory\nlater hit\nfactory\ninside\nfactory\nmiss\nfactory\nlater miss\nfactory\noutside\n",
    );
}

#[test]
fn when_range_rhs_early_return_skips_membership_and_later_selectors() {
    super::assert_both_native_entries(
        r#"fun later(): IntRange { println("later"); return 1..<5 }
fun probe(x: Int, leave: Boolean): Int {
    val bounds: IntRange = 1..<5
    return when (x) {
        in (if (leave) { println("return"); return 7 } else { bounds }) -> 1
        in later() -> 2
        else -> 3
    }
}
fun main() { println("${probe(1, true)}"); println("${probe(1, false)}"); println("${probe(5, false)}") }
"#,
        b"return\n7\n1\nlater\n3\n",
    );
}

#[test]
fn nullable_when_keeps_the_old_subject_but_later_reads_use_the_current_value() {
    super::assert_both_native_entries(
        r#"fun next(inout i: Int?): Int { i = 1; return 3 }
fun main() {
    var i: Int? = 0
    when (i) {
        next(&i) -> println("three")
        0 -> println("zero")
        null -> println("null")
        else -> println("other")
    }
    if (i == 1) println("modified")
    when ((i)) {
        null -> println("missing")
        else -> {
            println("${i + 1}")
            i = null
            if (i == null) println("cleared")
        }
    }
}
"#,
        b"zero\nmodified\n2\ncleared\n",
    );
}

#[test]
fn nullable_when_evaluates_each_reached_selector_once_even_on_a_null_subject() {
    super::assert_both_native_entries(
        r#"fun next(inout i: Int?): Int { println("next"); i = 1; return 3 }
fun main() {
    var i: Int? = null
    when (i) {
        next(&i) -> println("three")
        null -> println("null")
        next(&i) -> println("skipped")
        else -> println("other")
    }
    if (i == 1) println("modified")
    i = 3
    when (i) {
        next(&i) -> println("hit")
        next(&i) -> println("skipped")
        else -> println("other")
    }
}
"#,
        b"next\nnull\nmodified\nnext\nhit\n",
    );
}

#[test]
fn nullable_when_selector_assignment_keeps_the_rechecked_binding_in_the_body() {
    super::assert_both_native_entries(
        r#"fun test(x: Int?): Int {
    var i: Int? = x
    return when (i) {
        if (true) { i = 9; if (i == null) return 71; 3 } else return 72 -> i + 1
        null -> 99
        else -> 50
    }
}
fun main() { println("${test(3)} ${test(null)} ${test(5)}") }
"#,
        b"10 99 50\n",
    );
}

#[test]
fn nullable_when_inout_selector_keeps_its_proof_on_match_and_miss() {
    super::assert_both_native_entries(
        r#"fun mutate(inout i: Int?): Int { i = 9; return 0 }
fun test(x: Int?): Int {
    var i: Int? = x
    return when (i) {
        if (mutate(&i) == 0 && i != null) 3 else return 71 -> i + 1
        5 -> i + 1
        null -> 99
        else -> 50
    }
}
fun main() { println("${test(3)} ${test(null)} ${test(5)}") }
"#,
        b"10 99 10\n",
    );
}

#[test]
fn nullable_when_later_conditions_and_the_null_arm_see_the_new_binding() {
    super::assert_both_native_entries(
        r#"fun test(x: Int?): Int {
    var i: Int? = x
    return when (i) {
        if (true) { i = 9; if (i == null) return 71; 3 } else return 72 -> 40
        i - 4 -> 555
        null -> i + 1
        else -> i + 2
    }
}
fun main() { println("${test(3)} ${test(null)} ${test(5)} ${test(8)}") }
"#,
        b"40 10 555 11\n",
    );
}

#[test]
fn nested_nullable_when_rechecks_the_current_subject_after_a_selector_write() {
    super::assert_both_native_entries(
        r#"fun write(inout i: Int?): Int { i = 9; return 3 }
fun test(x: Int?, change: Boolean): Int {
    var i: Int? = x
    return when (i) {
        if (change) write(&i) else 3 -> when (i) { null -> 70; else -> i + 1 }
        5 -> when (i) { 9 -> i + 1; else -> 71 }
        null -> 99
        else -> 50
    }
}
fun main() { println("${test(3, true)} ${test(3, false)} ${test(5, true)}") }
"#,
        b"10 4 10\n",
    );
}

#[test]
fn nullable_when_refreshes_the_subject_proof_each_loop_iteration() {
    super::assert_both_native_entries(
        r#"fun loopCheck(v: Int?) {
    var x = v
    if (x == null) return
    var i = 0
    while (i < 3) {
        when (x) { null -> println("nil"); else -> println("${x + 1}") }
        x = i + 5
        i = i + 1
    }
}
fun main() { loopCheck(2) }
"#,
        b"3\n6\n7\n",
    );
}

#[test]
fn when_range_endpoint_result_propagates_original_error_before_any_later_effect() {
    super::assert_both_native_entries(
        r#"fun low(fail: Boolean): Result<Int, Int> {
    println("lo")
    if (fail) { return Err(71) }
    return Ok(1)
}
fun high(): Int { println("hi"); return 3 }

fun probe(n: Int, fail: Boolean): Result<Boolean, Int> {
    val hit = when (n) {
        0 -> true
        in (low(fail)?)..high() -> true
        else -> false
    }
    println("tail")
    return Ok(hit)
}

fun show(outcome: Result<Boolean, Int>): Unit {
    when (outcome) {
        is Ok -> println("ok:${outcome.success}")
        is Err -> println("err:${outcome.error}")
    }
}

fun main(): Unit {
    show(probe(2, false))
    show(probe(4, false))
    show(probe(2, true))
    show(probe(0, true))
}
"#,
        b"lo\nhi\ntail\nok:true\nlo\nhi\ntail\nok:false\nlo\nerr:71\ntail\nok:true\n",
    );
}

fn assert_membership_after_nullable_range_guard(membership: impl Fn(&str, &str) -> String) {
    let hit = membership("2", "present");
    let miss = membership("4", "present");
    let unreachable = membership("2", "missing");
    super::assert_both_native_entries(
        &format!(
            r#"fun main(): Unit {{
    val present: IntRange? = 1..3
    val missing: IntRange? = null
    if (present != null) {{
        val hit = {hit}
        val miss = {miss}
        println("${{hit}}")
        println("${{miss}}")
    }} else {{
        error("non-null range lost")
    }}
    if (missing != null) {{
        val skipped = {unreachable}
        println("unexpected:${{skipped}}")
    }} else {{
        println("absent")
    }}
}}
"#
        ),
        b"true\nfalse\nabsent\n",
    );
}

#[test]
fn binary_membership_reads_guarded_nullable_range_values() {
    assert_membership_after_nullable_range_guard(|key, range| format!("{key} in {range}"));
}

#[test]
fn when_membership_reads_guarded_nullable_range_values() {
    assert_membership_after_nullable_range_guard(|key, range| {
        format!("when ({key}) {{ in {range} -> true; else -> false }}")
    });
}

#[test]
fn single_integer_range_values_and_storage_execute() {
    let directory = TestDirectory::create();
    let source = directory.join("range.ko");
    let executable = directory.join("range");
    fs::write(
        &source,
        include_str!("../fixtures/integer-range-0328/success.ko"),
    )
    .unwrap();
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    assert!(
        built.stdout.is_empty() && built.stderr.is_empty(),
        "{built:?}"
    );
    let launched = std::process::Command::new(&executable).output().unwrap();
    assert_eq!(launched.status.code(), Some(0), "{launched:?}");
    assert_eq!(
        launched.stdout,
        include_bytes!("../fixtures/integer-range-0328/success.stdout")
    );
    assert!(launched.stderr.is_empty(), "{launched:?}");
    super::assert_build_entry_count(&directory.0, &executable, 2);
}
