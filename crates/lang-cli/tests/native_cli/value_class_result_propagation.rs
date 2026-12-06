//! Result propagation over concrete Copyable value classes.

use super::assert_both_native_entries;

#[test]
fn direct_result_field_projection_only_reads_on_success() {
    assert_both_native_entries(
        r#"value class Reading(val code: Int, val stamp: Long)

class Guard {
    deinit() { println("scope drop") }
}

class Failure(val text: String) {
    deinit() { println(this.text) }
}

fun load(stamp: Long, fail: Boolean): Result<Reading, Failure> {
    println("operand")
    if (fail) { return Err(Failure("original failure drop")) }
    return Ok(Reading(7, stamp))
}

fun relay(stamp: Long, fail: Boolean): Result<Long, Failure> {
    val guard = Guard()
    return Ok(((load(stamp, fail)?)).stamp)
}

fun show(own result: Result<Long, Failure>): Unit {
    when (result) {
        is Ok -> {
            val stamp = result.success
            if (stamp == 4294967297L) {
                println("present wide")
            } else {
                error("wrong stamp")
            }
        }
        is Err -> println("original failure returned")
    }
}

fun main(): Unit {
    show(relay(4294967297L, false))
    show(relay(0L, true))
}
"#,
        b"operand\nscope drop\npresent wide\n\
          operand\nscope drop\noriginal failure returned\noriginal failure drop\n",
    );
}

#[test]
fn copyable_value_class_result_preserves_fields_carrier_and_original_error() {
    assert_both_native_entries(
        r#"value class Reading(val code: Int, val stamp: Long)
value class Notice(val code: Int)

class Problem(val label: String) {
    deinit() { println(this.label) }
}

class Guard(val label: String) {
    deinit() { println(this.label) }
}

fun read(ok: Boolean): Result<Reading, Notice> {
    println("copy operand")
    if (ok) { return Ok(Reading(17, 2L)) }
    return Err(Notice(41))
}

fun copyRelay(ok: Boolean): Result<Reading, Notice> {
    val guard = Guard("copy scope drop")
    val carrier = read(ok)
    val value: Reading = carrier?
    if (value.code != 17) { error("copy code changed") }
    if (value.stamp != 2L) { error("copy stamp changed") }
    println("copy continued")
    return carrier
}

fun load(ok: Boolean): Result<Reading, Problem> {
    println("owned operand")
    if (ok) { return Ok(Reading(23, 90L)) }
    return Err(Problem("original error drop"))
}

fun relay(ok: Boolean): Result<Long, Problem> {
    val guard = Guard("owned scope drop")
    val value: Reading = load(ok)?
    if (value.code != 23) { error("owned copy changed") }
    println("owned continued")
    val stamp = value.stamp
    return Ok(stamp)
}

fun main(): Unit {
    val copyOk = copyRelay(true)
    when (copyOk) {
        is Ok -> {
            val value = copyOk.success
            if (value.code != 17) { error("carrier code changed") }
            if (value.stamp != 2L) { error("carrier stamp changed") }
            println("copy returned")
        }
        is Err -> error("expected copy ok")
    }
    val copyErr = copyRelay(false)
    when (copyErr) {
        is Ok -> error("expected copy err")
        is Err -> {
            val notice = copyErr.error
            if (notice.code != 41) { error("copy error changed") }
            println("copy error")
        }
    }
    val ownedOk = relay(true)
    when (ownedOk) {
        is Ok -> {
            if (ownedOk.success != 90L) { error("wrong stamp") }
            println("owned returned")
        }
        is Err -> error("expected owned ok")
    }
    val ownedErr = relay(false)
    when (ownedErr) {
        is Ok -> error("expected owned err")
        is Err -> println("owned returned error")
    }
    println("caller ending")
}
"#,
        b"copy operand\ncopy continued\ncopy scope drop\ncopy returned\n\
          copy operand\ncopy scope drop\ncopy error\n\
          owned operand\nowned continued\nowned scope drop\nowned returned\n\
          owned operand\nowned scope drop\nowned returned error\ncaller ending\noriginal error drop\n",
    );
}

#[test]
fn nullable_value_class_field_preserves_presence_through_result_repacking() {
    assert_both_native_entries(
        r#"value class Reading(val stamp: Long?)

class Guard {
    deinit() { println("drop") }
}

fun load(stamp: Long?, fail: Boolean): Result<Reading, Int> {
    println("input")
    if (fail) { return Err(73) }
    return Ok(Reading(stamp))
}

fun relay(stamp: Long?, fail: Boolean): Result<Long?, Int> {
    val guard = Guard()
    val reading = load(stamp, fail)?
    val value = reading.stamp
    return Ok(value)
}

fun show(result: Result<Long?, Int>): Unit {
    when (result) {
        is Ok -> {
            val stamp = result.success
            if (stamp == null) {
                println("null")
            } else if (stamp == 0L) {
                println("present zero")
            } else if (stamp == 4294967297L) {
                println("present wide")
            } else {
                error("wrong stamp")
            }
        }
        is Err -> {
            if (result.error != 73) { error("wrong error") }
            println("original error")
        }
    }
}

fun main(): Unit {
    show(relay(null, false))
    show(relay(0L, false))
    show(relay(4294967297L, false))
    show(relay(null, true))
}
"#,
        b"input\ndrop\nnull\ninput\ndrop\npresent zero\ninput\ndrop\npresent wide\ninput\ndrop\noriginal error\n",
    );
}

#[test]
fn nullable_value_class_field_reads_the_complete_borrowed_value() {
    assert_both_native_entries(
        r#"value class Reading(val stamp: Long?)

fun read(r: Reading): Long? = r.stamp

fun show(stamp: Long?): Unit {
    if (stamp == null) { println("null") }
    else if (stamp == 0L) { println("zero") }
    else if (stamp == 4294967297L) { println("wide") }
    else { error("wrong stamp") }
}

fun main(): Unit {
    show(read(Reading(null)))
    show(read(Reading(0L)))
    show(read(Reading(4294967297L)))
}
"#,
        b"null\nzero\nwide\n",
    );
}

#[test]
fn copies_enum_valued_field_from_owned_and_borrowed_value_classes() {
    assert_both_native_entries(
        r#"enum class Part { Number(number: Long), Empty }
value class Key(val label: String, val part: Part)
fun fromBorrow(key: Key): Long {
    val part = key.part
    if (part is Part.Number) { return part.number }
    return 0L
}
fun fromLocal(): Long {
    val key = Key("local".clone(), Part.Number(4294967298L))
    val part = key.part
    if (part is Part.Number) { return part.number }
    return 0L
}
fun main(): Unit {
    val key = Key("borrow".clone(), Part.Number(4294967297L))
    println("${fromBorrow(key)}")
    println(key.label.clone())
    println("${fromLocal()}")
    println("${fromBorrow(Key("empty".clone(), Part.Empty))}")
}
"#,
        b"4294967297\nborrow\n4294967298\n0\n",
    );
}

#[test]
fn copies_enum_field_through_inout_without_moving_the_outer_value() {
    assert_both_native_entries(
        r#"enum class Part { Number(number: Long), Empty }
value class Key(val label: String, val part: Part)
fun inspect(inout key: Key): Part = key.part
fun main(): Unit {
    var key = Key("unchanged".clone(), Part.Number(4294967297L))
    val part = inspect(&key)
    if (part is Part.Number) { println("${part.number}") }
    println(key.label.clone())
}
"#,
        b"4294967297\nunchanged\n",
    );
}
