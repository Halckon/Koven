use super::assert_both_native_entries;

#[test]
fn result_propagation_short_circuits_nested_interpolation_and_closes_guard() {
    assert_both_native_entries(
        r#"class Guard(val mode: Int) { deinit() { println("closed ${this.mode}") } }
fun number(mode: Int): Result<Int, String> {
    println("number")
    if (mode == 1) { return Err("bad number ${mode}") }
    return Ok(42)
}
fun text(mode: Int): Result<String, String> {
    println("text")
    if (mode == 2) { return Err("bad text ${mode}") }
    return Ok("ready".clone())
}
fun suffix(): String { println("suffix"); return "!" }
fun format(mode: Int): Result<String, String> {
    val guard = Guard(mode)
    return Ok("value=${if (mode == 3) 7 else number(mode)?}, ${"text=${text(mode)?}"}${suffix()}")
}
fun show(mode: Int): Unit {
    val result = format(mode)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println("error: " + result.error)
    }
}
fun main(): Unit { show(0); show(1); show(2); show(3) }
"#,
        b"number\ntext\nsuffix\nclosed 0\nvalue=42, text=ready!\n\
          number\nclosed 1\nerror: bad number 1\n\
          number\ntext\nclosed 2\nerror: bad text 2\n\
          text\nsuffix\nclosed 3\nvalue=7, text=ready!\n",
    );
}

#[test]
fn active_result_error_display_borrows_for_each_interpolation() {
    assert_both_native_entries(
        include_str!("../fixtures/active-result-error-display-0751/repeated-display.ko"),
        include_bytes!("../fixtures/active-result-error-display-0751/repeated-display.stdout"),
    );
}

#[test]
fn text_log_summary_interpolates_an_active_error_with_a_constant_formatter() {
    let program = include_str!("../../../../conformance/programs/text_log_summary/main.ko");
    let formatter = r#"override fun toString(): String = when (this) {
        is BadLine -> "line ${line}: " + detail
        is BadUtf8 -> "invalid utf-8 at byte ${offset}"
    }"#;
    assert!(program.contains(formatter));
    let source = program.replacen(
        formatter,
        r#"override fun toString(): String = "parse failure""#,
        1,
    );
    let oracle = include_str!("../../../../conformance/programs/text_log_summary/expected.txt");
    assert!(oracle.contains("err: line 2: bad digit"));
    let expected = oracle.replacen("err: line 2: bad digit", "err: parse failure", 1);
    assert_both_native_entries(&source, expected.as_bytes());
}

#[test]
fn ordinary_class_field_display_still_uses_its_declared_formatter() {
    assert_both_native_entries(
        r#"class Issue(val text: String) : Display {
    override fun toString(): String = this.text.clone()
}
class Envelope(val issue: Issue)
fun describe(own envelope: Envelope): String = "item: ${envelope.issue}"
fun main(): Unit { println(describe(Envelope(Issue("field é\0value")))) }
"#,
        "item: field é\0value\n".as_bytes(),
    );
}

#[test]
fn explicit_display_reuses_the_borrowed_value_class_field() {
    assert_both_native_entries(
        r#"enum class Setting : Display {
    Number(n: Int), Text(s: String);
    override fun toString(): String = "formatted"
}
value class Entry(val key: String, val setting: Setting)
fun main(): Unit {
    val es = listOf(Entry("x", Setting.Text("owned".clone())))
    for (e in es) {
        println((e.setting).toString())
        println(e.key)
        println("${e.setting}")
    }
}
"#,
        b"formatted\nx\nformatted\n",
    );
}

#[test]
fn active_copyable_result_fields_use_their_display_in_source_order() {
    assert_both_native_entries(
        r#"value class Label(val count: Int) : Display {
    override fun toString(): String {
        println("format ${count}")
        return "count=${count}"
    }
}

class Guard {
    deinit() { println("scope drop") }
}

fun step(order: Int): Int {
    println("eval ${order}")
    return order
}

fun make(ok: Boolean): Result<Label, Label> {
    if (ok) { return Ok(Label(7)) }
    return Err(Label(9))
}

fun report(ok: Boolean): String {
    val guard = Guard()
    val result = make(ok)
    when (result) {
        is Ok -> return "ok[${step(1)}|${result.success}|${step(2)}]"
        is Err -> return "err[${step(3)}|${result.error}|${step(4)}]"
    }
}

fun main(): Unit {
    println(report(true))
    println(report(false))
}
"#,
        b"eval 1\nformat 7\neval 2\nscope drop\nok[1|count=7|2]\n\
          eval 3\nformat 9\neval 4\nscope drop\nerr[3|count=9|4]\n",
    );
}

#[test]
fn active_user_enum_value_fields_dispatch_display_with_declared_layout() {
    assert_both_native_entries(
        r#"value class Label(val code: Int, val stamp: Long) : Display {
    override fun toString(): String {
        println("format ${code}")
        return "label=${code}:${stamp}"
    }
}

enum class Envelope { Wrap(sibling: Int, label: Label), Empty }

fun make(wrap: Boolean): Envelope {
    if (wrap) { return Envelope.Wrap(11, Label(7, 4294967297L)) }
    return Envelope.Empty
}

fun main(): Unit {
    val original = make(true)
    val copy = original
    when (copy) {
        is Envelope.Wrap -> {
            if (copy.sibling != 11) { error("wrong sibling") }
            val label = copy.label
            println("local[${label}]")
            println("direct[${copy.label}]")
        }
        is Envelope.Empty -> error("missing payload")
    }

    val empty = make(false)
    when (empty) {
        is Envelope.Wrap -> error("wrong tag")
        is Envelope.Empty -> println("empty")
    }
}
"#,
        b"format 7\nlocal[label=7:4294967297]\nformat 7\ndirect[label=7:4294967297]\nempty\n",
    );
}

#[test]
fn value_class_string_field_interpolation_and_generic_display_on_both_entries() {
    assert_both_native_entries(
        r#"value class SBox(val v: String) : Display {
    override fun toString(): String = "SBox(${v})"
}

value class ExplicitBox(val v: String) : Display {
    override fun toString(): String = "Explicit(${this.v})"
}

value class Box<T : Display>(val v: T) : Display {
    override fun toString(): String = "Box(${v})"
}

fun <T : Display> show(x: T): String = "${x}"

fun main(): Unit {
    val s = SBox("alpha".clone())
    println("${s.v}")
    println("${s}")
    println(show(ExplicitBox("beta".clone())))
    println(show(Box("gamma".clone())))
    println(show(Box(42)))
}
"#,
        b"alpha\nSBox(alpha)\nExplicit(beta)\nBox(gamma)\nBox(42)\n",
    );
}
