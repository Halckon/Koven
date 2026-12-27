use super::assert_runs;

#[test]
fn borrowed_record_arguments_use_the_field_loan_until_the_call_returns() {
    assert_runs(
        r#"class Item(val label: String)
class Owner(val items: MutableList<Item>)
fun show(x: Item): Unit { println(x.label) }
fun read(o: Owner): Unit { show(o.items[0]) }
fun main(): Unit {
    val o = Owner(mutableListOf(Item("first")))
    read(o)
    show(o.items[0])
}"#,
        b"first\nfirst\n",
    );
}

#[test]
fn replacing_owned_records_commits_before_releasing_the_previous_element() {
    assert_runs(
        r#"class Job(val id: Int) {
    deinit() { println("drop ${this.id}") }
}
class Queue(var jobs: MutableList<Job>) {
    inout fun put(own item: Job): Unit { this.jobs[0] = item }
}
fun index(): Int {
    println("index")
    return 0
}
fun make(): Job {
    println("make")
    return Job(2)
}
fun replace(inout jobs: MutableList<Job>): Unit { jobs[index()] = make() }
fun main(): Unit {
    var jobs = mutableListOf(Job(1))
    replace(&jobs)
    println("committed")
    var q = Queue(jobs)
    q.put(Job(3))
    println("done")
}"#,
        b"index\nmake\ndrop 1\ncommitted\ndrop 2\ndone\ndrop 3\n",
    );
}

#[test]
fn borrowed_string_fields_of_elements_are_read_without_moving_the_record() {
    assert_runs(
        r#"class Row(val label: String) {
    deinit() { println("drop ${this.label}") }
}
fun main(): Unit {
    val rows = listOf(Row("a"), Row("b"))
    val first = rows[0].label.clone()
    val line = rows[1].label + "!"
    println(first)
    println(line)
    println("${rows[0].label < rows[1].label}")
}"#,
        b"a\nb!\ntrue\ndrop b\ndrop a\n",
    );
}

#[test]
fn field_iteration_releases_the_source_and_any_local_owner_loan_on_exit() {
    assert_runs(
        r#"class Rows(val lines: MutableList<String>) {
    deinit() { println("drop") }
}
fun found(rows: Rows): Boolean {
    for (s in rows.lines) {
        if (s == "second") return true
    }
    return false
}
fun main(): Unit {
    val rows = Rows(mutableListOf("first","second"))
    for (s in rows.lines) { println(s) }
    println("${found(rows)}")
}"#,
        b"first\nsecond\ntrue\ndrop\n",
    );
}

#[test]
fn iteration_over_a_borrowed_field_ends_before_return_or_error_propagation() {
    assert_runs(
        r#"import koven.io.*
class Rows(val lines: MutableList<String>)
fun found(rows: Rows): Boolean {
    borrow val lines = rows.lines
    for (s in lines) {
        if (s == "second") return true
    }
    return false
}
fun main(): Result<Unit, IoError> {
    val rows = Rows(mutableListOf("first","second"))
    println("${found(rows)}")
    borrow val lines = rows.lines
    for (s in lines) { println(s) }
    stdout.flush()?
    return stderr.flush()
}"#,
        b"true\nfirst\nsecond\n",
    );
}

#[test]
fn literal_array_iteration_releases_storage_on_return_and_exhaustion() {
    assert_runs(
        r#"enum class Event { Read, Write }
fun show(e: Event): Int = when (e) {
    is Event.Read -> 1
    is Event.Write -> 2
}
fun lookup(key: String): String {
    if (key == "") return "empty"
    for (s in arrayOf("a","b")) {
        if (s == key) return "yes"
    }
    return "no"
}
fun main(): Unit {
    for (e in arrayOf(Event.Read,Event.Write)) { println("${show(e)}") }
    println(lookup("b"))
    println(lookup("c"))
}"#,
        b"1\n2\nyes\nno\n",
    );
}

#[test]
fn duration_from_a_member_call_can_be_read_without_a_named_binding() {
    assert_runs(
        r#"import koven.time.*
fun main(): Unit {
    val start = markNow()
    val n = start.elapsedNow().inWholeNanoseconds
    println("${n >= 0L}")
}"#,
        b"true\n",
    );
}

#[test]
fn capture_free_array_initializer_in_an_outer_callback_uses_its_own_index() {
    assert_runs(
        r#"import koven.text.*
fun main(): Unit {
    println(buildString { out ->
        val bits = Array<Boolean>(3) { i -> i == 1 }
        out.append(bits.size)
        if (bits[1]) out.append("!") else out.append("?")
    })
}"#,
        b"3!\n",
    );
}

#[test]
fn synchronous_string_builder_returns_ownership_and_releases_the_captured_counter() {
    assert_runs(
        r#"import koven.text.*
fun main(): Unit {
    var i = 0
    val s = buildString { out ->
        while (i < 3) {
            out.append(i)
            i = i + 1
        }
    }
    println(s)
    println(i.toString())
}"#,
        b"012\n3\n",
    );
}

#[test]
fn propagation_closes_nested_iterations_before_the_shared_parent() {
    assert_runs(
        r#"class Rows(val lines: MutableList<String>) {
    deinit() { println("drop") }
}
fun step(s: String): Result<Int,String> {
    if (s == "b") return Err("bad")
    return Ok(1)
}
fun test(): Result<Int,String> {
    val rows = Rows(mutableListOf("a","b"))
    borrow val lines = rows.lines
    for (s in lines) {
        for (t in lines) { val v = step(t)? }
    }
    return Ok(2)
}
fun main(): Unit {
    if (test() is Err) println("bad")
}"#,
        b"drop\nbad\n",
    );
}

#[test]
fn each_nested_iteration_releases_its_own_binding_before_dropping_its_owner() {
    let source = r#"class Rows(val name: String, val lines: MutableList<String>) {
    deinit() { println(this.name) }
}
fun step(s: String): Result<Int,String> {
    if (s == "b") return Err("bad")
    return Ok(1)
}
fun test(): Result<Int,String> {
    val rows = Rows("outer",mutableListOf("a"))
    borrow val lines = rows.lines
    for (s in lines) {
        val more = Rows("inner",mutableListOf("a","b"))
        borrow val all = more.lines
        for (t in all) { val v = step(t)? }
    }
    return Ok(2)
}
fun main(): Unit {
    if (test() is Err) println("bad")
}"#;
    assert_runs(source, b"inner\nouter\nbad\n");
    let explicit = source.replace("val v = step(t)?", r#"if (t == "b") return Err("bad")"#);
    assert_runs(&explicit, b"inner\nouter\nbad\n");
}
