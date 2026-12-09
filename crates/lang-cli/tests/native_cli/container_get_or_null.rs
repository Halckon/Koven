use super::assert_both_native_entries;

#[test]
fn container_get_or_null_borrows_stable_and_active_result_fields() {
    assert_both_native_entries(
        r#"
value class Reading<T>(val measure: T, val live: Boolean)
class Rows(val entries: Array<Reading<Long>?>) {
    deinit() { println("drop rows") }
}
class Trace { deinit() { println("drop trace") } }

fun readings(): Array<Reading<Long>?> =
    arrayOf<Reading<Long>?>(null, Reading<Long>(0L, false), Reading<Long>(5000000000L, true))

fun index(value: Int, ok: Boolean): Result<Int, Int> {
    println("index")
    if (ok) { return Ok(value) }
    return Err(31)
}

fun stable(): Unit {
    val rows = Rows(readings())
    val hit = rows.entries.getOrNull(2)
    val empty = rows.entries.getOrNull(0)
    val miss = rows.entries.getOrNull(-1)
    if (empty != null || miss != null || hit == null) { error("field presence") }
    if (hit.measure != 5000000000L || !hit.live) { error("field payload") }
    println("stable")
}

fun produce(ok: Boolean): Result<Array<Reading<Long>?>, List<Int>> {
    if (ok) { return Ok(readings()) }
    return Err(listOf(42))
}

fun read(ok: Boolean, indexOk: Boolean): Result<Int, Int> {
    val state = Trace()
    val carrier = produce(ok)
    when (carrier) {
        is Ok -> {
            val hit = (carrier.success).getOrNull(index(1, indexOk)?)
            if (hit == null) { error("expected zero payload") }
            if (hit.measure != 0L || hit.live) { error("zero payload") }
            if (carrier.success.getOrNull(3) != null) { error("upper bound") }
            return Ok(7)
        }
        is Err -> {
            val hit = carrier.error.getOrNull(index(0, indexOk)?)
            if (hit != 42 || carrier.error.getOrNull(-1) != null) { error("err bounds") }
            return Ok(9)
        }
    }
}

fun report(ok: Boolean, indexOk: Boolean): Unit {
    val result = read(ok, indexOk)
    when (result) {
        is Ok -> println("ok ${result.success}")
        is Err -> println("err ${result.error}")
    }
}

fun main(): Unit {
    stable()
    report(true, true)
    report(true, false)
    report(false, true)
    report(false, false)
}
"#,
        b"stable\ndrop rows\nindex\ndrop trace\nok 7\nindex\ndrop trace\nerr 31\nindex\ndrop trace\nok 9\nindex\ndrop trace\nerr 31\n",
    );
}

#[test]
fn container_get_or_null_preserves_order_and_checks_bounds_before_reading() {
    assert_both_native_entries(
        r#"
fun newArray(): Array<Int> {
    println("receiver")
    return arrayOf(7, 9)
}
fun nextIndex(index: Int): Int {
    println("index")
    return index
}
fun fromList(items: List<Int>, index: Int): Int? {
    return items.getOrNull(index = index)
}
fun main(): Unit {
    val value = newArray().getOrNull(nextIndex(1))
    if (value == null) { error("array hit") }
    if (value != 9) { error("array hit") }
    val list = listOf(3, 5)
    val found = fromList(list, 0)
    if (found == null) { error("list bounds") }
    if (found != 3) { error("list bounds") }
    if (fromList(list, -2147483648) != null) { error("list bounds") }
    if (fromList(list, 2) != null) { error("list bounds") }
    if (fromList(list, 2147483647) != null) { error("list bounds") }
    var empty = mutableListOf<Int>()
    if (empty.getOrNull(0) != null) { error("empty") }
    empty.add(12)
    val first = empty.getOrNull(0)
    if (first == null) { error("mutable list") }
    if (first != 12) { error("mutable list") }
    if (empty.getOrNull(1) != null) { error("mutable list") }
    println("bounds")
}
"#,
        b"receiver\nindex\nbounds\n",
    );
}

#[test]
fn container_get_or_null_preserves_an_already_nullable_element() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    val items = listOf<Int?>(null, 42)
    val absent: Int? = items.getOrNull(0)
    val present: Int? = items.getOrNull(1)
    val missing: Int? = items.getOrNull(2)
    if (absent != null) { error("nullable result") }
    if (present == null) { error("nullable result") }
    if (present != 42) { error("nullable result") }
    if (missing != null) { error("nullable result") }
    println("nullable")
}
"#,
        b"nullable\n",
    );
}

#[test]
fn container_get_or_null_handles_copyable_values_and_terminating_indices() {
    assert_both_native_entries(
        r#"
value class Point(val x: Int)
fun <T : Copyable> first(items: List<T>): T? {
    return items.getOrNull(0)
}
fun early(): Int? {
    return listOf(7).getOrNull(return null)
}
fun main(): Unit {
    val point = first(listOf(Point(5)))
    if (point == null || point.x != 5) { error("copyable aggregate") }
    if (early() != null) { error("index must return before access") }
    println("copy and exit")
}
"#,
        b"copy and exit\n",
    );
}

#[test]
fn container_get_or_null_releases_index_borrows_on_result_propagation() {
    assert_both_native_entries(
        r#"
class Cleanup(val label: String) {
    deinit() { println("drop " + this.label) }
}
fun index(ok: Boolean): Result<Int, Int> {
    println("index")
    if (ok) { return Ok(0) }
    return Err(73)
}
fun make(): List<Int> {
    println("receiver")
    return listOf(11)
}
fun named(ok: Boolean): Result<Int, Int> {
    val cleanup = Cleanup("named")
    val values = listOf(7)
    val value = values.getOrNull(index(ok)?)
    if (value == null) { error("expected named hit") }
    return Ok(value)
}
fun temporary(ok: Boolean): Result<String, Int> {
    val cleanup = Cleanup("temporary")
    val value = make().getOrNull(index(ok)?)
    if (value == null) { error("expected temporary hit") }
    return Ok("hit ${value}")
}
fun showNamed(result: Result<Int, Int>): Unit {
    when (result) {
        is Ok -> println("hit ${result.success}")
        is Err -> println("err ${result.error}")
    }
}
fun showTemporary(own result: Result<String, Int>): Unit {
    when (result) {
        is Ok -> println(result.success)
        is Err -> println("err ${result.error}")
    }
}
fun main(): Unit {
    showNamed(named(true))
    showNamed(named(false))
    showTemporary(temporary(true))
    showTemporary(temporary(false))
}
"#,
        b"index\ndrop named\nhit 7\nindex\ndrop named\nerr 73\nreceiver\nindex\ndrop temporary\nhit 11\nreceiver\nindex\ndrop temporary\nerr 73\n",
    );
}

#[test]
fn container_get_or_null_cleans_unit_receiver_when_index_propagates() {
    assert_both_native_entries(
        r#"
fun nextIndex(ok: Boolean): Result<Int, Int> {
    println("index")
    if (ok) { return Ok(0) }
    return Err(31)
}
fun read(ok: Boolean): Result<Int, Int> {
    val hit = listOf(println("element")).getOrNull(nextIndex(ok)?)
    if (hit == null) { error("expected Unit") }
    return Ok(7)
}
fun show(ok: Boolean): Unit {
    val result = read(ok)
    when (result) {
        is Ok -> println("ok ${result.success}")
        is Err -> println("err ${result.error}")
    }
}
fun main(): Unit {
    show(true)
    show(false)
}
"#,
        b"element\nindex\nok 7\nelement\nindex\nerr 31\n",
    );
}

#[test]
fn container_get_or_null_retires_grouped_receiver_aliases_between_calls() {
    assert_both_native_entries(
        r#"
fun make(value: Int): List<Int> {
    println("receiver")
    return listOf(value)
}
fun index(ok: Boolean): Result<Int, Int> {
    println("index")
    if (ok) { return Ok(0) }
    return Err(31)
}
fun read(ok: Boolean): Result<Int, Int> {
    val first = ((make(7))).getOrNull(index(ok)?)
    if (first == null) { error("missing first") }
    val second = (make(9)).getOrNull(index(true)?)
    if (second == null) { error("missing second") }
    return Ok(first + second)
}
fun show(ok: Boolean): Unit {
    val result = read(ok)
    when (result) {
        is Ok -> println("ok ${result.success}")
        is Err -> println("err ${result.error}")
    }
}
fun main(): Unit {
    show(true)
    show(false)
}
"#,
        b"receiver\nindex\nreceiver\nindex\nok 16\nreceiver\nindex\nerr 31\n",
    );
}
