//! SPEC-1107、1110：条件或分支提前退出可交付父对象，正常臂仍从原字段读取。
use super::{assert_check_rejects, assert_checks, assert_index_abort, assert_runs};

#[test]
fn field_index_predicate_returns_only_when_the_call_is_reached() {
    let program = r#"class Holder(val xs: List<Int?>) { deinit() { println("drop") } }
fun pred(n: Int): Boolean { println("bad pred"); return true }
fun take(own h: Holder): Int { println("take"); return 3 }
fun index(): Int { println("index"); return 0 }
fun show(b: Boolean): Int {
    val h = Holder(listOf<Int?>(9))
    val v = h.xs[INDEX]!!
    return v
}
fun main() { println("v ${show(true)}"); println("v ${show(false)}") }
"#;
    let and = program.replace("INDEX", "if (b && pred(return take(h))) 1 else index()");
    assert_checks(&and);
    assert_runs(&and, b"take\ndrop\nv 3\nindex\ndrop\nv 9\n");
    assert_index_abort(
        &and.replace("return 0", "return 1"),
        b"take\ndrop\nv 3\nindex\n",
        1,
    );
    for index in [
        "if (b || pred(return take(h))) index() else 1",
        "when { b -> index(); pred(return take(h)) -> 1; else -> 0 }",
    ] {
        let source = program.replace("INDEX", index);
        assert_checks(&source);
        assert_runs(&source, b"index\ndrop\nv 9\ntake\ndrop\nv 3\n");
    }
    let prefix = and
        .replace("pred(n:", "pred(first: Int, n:")
        .replace("pred(return", "pred(index(), return");
    assert_checks(&prefix);
    assert_runs(&prefix, b"index\ntake\ndrop\nv 3\nindex\ndrop\nv 9\n");
    let borrowed = and
        .replace("pred(n:", "pred(h: Holder, n:")
        .replace("pred(return", "pred(h, return");
    assert_check_rejects(&borrowed, "L0135", "move conflicts with an active loan");
}

#[test]
fn field_index_predicate_handles_required_operands_in_a_short_circuit_chain() {
    let program = r#"class Holder(val xs: List<Int?>) { deinit() { println("drop") } }
fun pred(n: Int): Boolean { println("bad pred"); return true }
fun take(own h: Holder): Int { println("take"); return 3 }
fun show(b: Boolean): Int {
    val h = Holder(listOf<Int?>(9))
    val v = h.xs[if (b && (OPERAND)) 1 else 0]!!
    return v
}
fun main() { println("v ${show(true)}"); println("v ${show(false)}") }
"#;
    for operand in [
        "true && !(pred(return take(h)))",
        "pred(return take(h)) && true",
    ] {
        let source = program.replace("OPERAND", operand);
        assert_checks(&source);
        assert_runs(&source, b"take\ndrop\nv 3\ndrop\nv 9\n");
    }
}

#[test]
fn field_index_predicate_break_in_an_inner_loop_preserves_the_outer_read() {
    let program = r#"class Holder(val xs: List<Int?>) { deinit() { println("drop") } }
fun pred(n: Int): Boolean { println("bad pred"); return true }
fun show(b: Boolean) {
    val h = Holder(listOf<Int?>(9))
    val v = h.xs[if (b) {
        while (b) { if (b && pred(break)) { println("bad") } }
        0
    } else 0]!!
    println("v ${v}")
}
fun main() { show(true); show(false) }
"#;
    assert_checks(program);
    assert_runs(program, b"v 9\ndrop\nv 9\ndrop\n");
}

#[test]
fn owner_moves_only_on_the_returning_arm() {
    let source = r#"class Holder(val xs: List<Int?>)
fun consume(own h: Holder) { println("consume") }
fun show(b: Boolean) {
    val h = Holder(listOf<Int?>(7))
    h.xs[if (b) { consume(h); return } else 0]!!
    println("after")
}
fun main() { show(true); show(false) }
"#;
    assert_checks(source);
    assert_runs(source, b"consume\nafter\n");
    assert_check_rejects(
        &source.replace("return }", "0 }"),
        "L0131",
        "use of moved value",
    );
    assert_check_rejects(
        &source.replace("Int?", "String?").replace("(7)", r#"("a")"#),
        "L0136",
        "cannot move a non-Copyable element",
    );
}

#[test]
fn initializer_and_loop_exits_also_prevent_an_element_read() {
    for exit in ["val stop: Int = return", "loop { return }"] {
        let source = r#"class Holder(val xs: List<Int?>)
fun consume(own h: Holder) { println("take") }
fun show(b: Boolean) {
    val h = Holder(listOf<Int?>(7))
    h.xs[if (b) { consume(h); EXIT } else 0]!!
    println("after")
}
fun main() { show(true); show(false) }
"#
        .replace("EXIT", exit);
        assert_checks(&source);
        assert_runs(&source, b"take\nafter\n");
    }
}

#[test]
fn explicit_blocks_end_the_field_loan_before_the_owner_transfer() {
    for arm in [
        "block { take(h); return }",
        "take(h); block { return }",
        "block { take(h); block { return } }",
    ] {
        let source = r#"class Holder(val xs: List<Int?>) { deinit() { println("drop") } }
fun take(own h: Holder) { println("take") }
fun show(b: Boolean) {
    val h = Holder(listOf<Int?>(9))
    val v = h.xs[if (b) { ARM } else 0]!!
    println("v ${v}")
}
fun main() { show(true); show(false) }
"#
        .replace("ARM", arm);
        assert_checks(&source);
        assert_runs(&source, b"take\ndrop\nv 9\ndrop\n");
    }
}

#[test]
fn elvis_delivers_the_parent_only_on_the_null_edge() {
    let source = r#"class Holder(val xs: List<Int?>) { deinit() { println("drop") } }
fun take(own h: Holder): Int { println("take"); return 3 }
fun show(n: Int?): Int {
    val h = Holder(listOf<Int?>(9))
    val v = h.xs[n ?: return take(h)]!!
    return v
}
fun main() { println("v ${show(null)}"); println("v ${show(0)}") }
"#;
    assert_checks(source);
    assert_runs(source, b"take\ndrop\nv 3\ndrop\nv 9\n");
    assert_index_abort(
        &source.replace("show(0)", "show(1)"),
        b"take\ndrop\nv 3\n",
        1,
    );
}

#[test]
fn owned_elvis_only_delivers_an_existing_payload_to_the_index_call() {
    let source = r#"class Number(val index: Int) { deinit() { println("drop number") } }
class Holder(val xs: List<Int?>) { deinit() { println("drop holder") } }
fun maybe(stop: Boolean): Number? {
    println("maybe")
    if (stop) return null
    return Number(0)
}
fun num(own p: Number): Int { println("num"); return p.index }
fun take(own h: Holder): Int { println("take"); return 3 }
fun show(stop: Boolean): Int {
    val h = Holder(listOf<Int?>(9))
    val v = h.xs[num(maybe(stop) ?: return take(h))]!!
    return v
}
fun main() { println("v ${show(true)}"); println("v ${show(false)}") }
"#;
    assert_checks(source);
    assert_runs(
        source,
        b"maybe\ntake\ndrop holder\nv 3\nmaybe\nnum\ndrop number\ndrop holder\nv 9\n",
    );
}

#[test]
fn a_real_borrow_from_an_earlier_argument_still_protects_the_owner() {
    assert_check_rejects(
        r#"class Holder(val xs: List<Int?>)
fun use(h: Holder, n: Int) {}
fun consume(own h: Holder) {}
fun show(b: Boolean) {
    val h = Holder(listOf<Int?>(7))
    use(h, h.xs[if (b) { consume(h); return } else 0]!!)
}
fun main() { show(true) }
"#,
        "L0135",
        "move conflicts with an active loan",
    );
}

#[test]
fn unit_insert_evaluates_the_position_but_writes_only_on_the_reading_arm() {
    let source = r#"class Source(val xs: List<Unit>) { deinit() { println("drop") } }
fun consume(own h: Source) { println("take") }
fun position(): Int { println("position"); return 0 }
fun index(): Int { println("index"); return 0 }
fun insert(stop: Boolean) {
    val h = Source(listOf(println("source")))
    var ys = mutableListOf<Unit?>(null)
    ys.insertAt(position(), h.xs[if (stop) { consume(h); return } else index()])
    if (ys[0] == null || ys[1] != null) { error("wrong presence") }
    println("after")
}
fun main() { insert(true); insert(false) }
"#;
    assert_checks(source);
    assert_runs(
        source,
        b"source\nposition\ntake\ndrop\nsource\nposition\nindex\nafter\ndrop\n",
    );
}

#[test]
fn replacing_on_the_else_arm_preserves_the_normal_read_and_bounds_check() {
    let source = r#"class Holder(val id: Int, val xs: List<Int?>) {
    deinit() { println("drop ${this.id}") }
}
class Guard() { deinit() { println("guard") } }
fun index(): Int { println("index"); return 0 }
fun show(read: Boolean) {
    var h = Holder(1, listOf<Int?>(7))
    val guard = Guard()
    val value = ((h.xs))[(if (read) index() else {
        h = Holder(2, listOf<Int?>(9))
        return
    })]!!
    println("value ${value}")
}
fun main() { show(false); show(true) }
"#;
    assert_checks(source);
    assert_runs(
        source,
        b"drop 1\nguard\ndrop 2\nindex\nvalue 7\nguard\ndrop 1\n",
    );
    assert_index_abort(
        &source.replace("return 0", "return 1"),
        b"drop 1\nguard\ndrop 2\nindex\n",
        1,
    );
}

#[test]
fn nested_indices_release_innermost_first_only_if_the_branch_exits_the_read() {
    let source = r#"class Holder(val id: Int, val xs: List<Int?>) {
    deinit() { println("drop ${this.id}") }
}
fun consume(own h: Holder) { println("take") }
fun show(stop: Boolean) {
    val outer = Holder(1, listOf<Int?>(9))
    val inner = Holder(2, listOf<Int?>(0))
    val value = outer.xs[inner.xs[when (stop) {
        true -> { consume(outer); return }
        false -> 0
    }]!!]!!
    println("value ${value}")
}
fun main() { show(true); show(false) }
"#;
    assert_checks(source);
    assert_runs(source, b"take\ndrop 1\ndrop 2\nvalue 9\ndrop 2\ndrop 1\n");
}

#[test]
fn nested_loop_and_lambda_exits_still_reach_the_element() {
    for inner in [
        "while (b) { if (b) { break } }",
        "block { val f: () -> Unit = { return }; f() }",
    ] {
        let source = r#"class Holder(val xs: List<Int?>)
fun show(b: Boolean) {
    val h = Holder(listOf<Int?>(9))
    val v = h.xs[if (b) { INNER; 0 } else 0]!!
    println("value ${v}")
}
fun main() { show(true); show(false) }
"#
        .replace("INNER", inner);
        assert_checks(&source);
        assert_runs(&source, b"value 9\nvalue 9\n");
    }
}

#[test]
fn loop_exit_ends_the_field_projection_before_delivering_the_owner() {
    for jump in ["break", "continue"] {
        let source = r#"class Holder(val xs: List<Int?>) { deinit() { println("drop") } }
fun consume(own h: Holder) { println("consume") }
fun main() {
    var more = true
    while (more) {
        val h = Holder(listOf<Int?>(7))
        more = false
        h.xs[if (more) 0 else { consume(h); JUMP }]
        println("bad")
    }
    println("after")
}
"#
        .replace("JUMP", jump);
        assert_checks(&source);
        assert_runs(&source, b"consume\ndrop\nafter\n");
    }
}
