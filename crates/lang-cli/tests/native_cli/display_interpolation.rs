use super::assert_both_native_entries;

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
