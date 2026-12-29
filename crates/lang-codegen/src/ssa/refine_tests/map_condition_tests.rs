use super::*;
use crate::test_support::diagnostics::assert_diagnostic;

#[test]
fn early_exit_move_only_reassignment_drops_both_owners_cleanly() {
    let source = r#"fun test_early_exit(flag: Boolean): Unit {
        var a = "first".clone()
        if (flag) {
            a = "second".clone()
            println(a)
            return
        }
        println("not-reached")
    }
    fun main(): Unit {
        test_early_exit(true)
    }"#;
    counted(source, 2, b"second\n");
}

#[test]
fn move_only_map_remove_direct_conditions_and_branch_exits() {
    let source = r#"class Tracked(val tag: String, val code: Int) {
        deinit() {
            println(this.tag)
        }
    }

    fun branch_return(key: String): Int {
        var m = mutableMapOf<String, Tracked>()
        m["r_hit"] = Tracked("drop-r_hit", 1)
        if (m.remove(key) != null) {
            println("ret-hit")
            return 10
        } else {
            println("ret-miss")
            return 20
        }
    }

    fun loop_break_continue(): Int {
        var m = mutableMapOf<String, Tracked>()
        m["c1"] = Tracked("drop-c1", 1)
        m["b1"] = Tracked("drop-b1", 1)
        var i = 0
        var count = 0
        while (i < 3) {
            i = i + 1
            if (m.remove("c1") != null) {
                println("loop-continue")
                continue
            }
            if (m.remove("b1") != null) {
                println("loop-break")
                break
            }
            count = count + 1
        }
        return count
    }

    fun main(): Unit {
        var m = mutableMapOf<String, Tracked>()
        m["hit1"] = Tracked("drop-hit1", 1)
        m["hit2"] = Tracked("drop-hit2", 1)
        m["s1"] = Tracked("drop-s1", 1)
        m["s2"] = Tracked("drop-s2", 1)

        // 1. Direct if != null (hit vs miss)
        if (m.remove("hit1") != null) {
            println("hit1-then")
        } else {
            println("hit1-else-unreachable")
        }
        if (m.remove("miss1") != null) {
            println("miss1-then-unreachable")
        } else {
            println("miss1-else")
        }

        // 1b. Named MoveOnly remove result entering NullableBranch with proof view and borrow
        m["named1"] = Tracked("view-named1", 42)
        val rem_named = m.remove("named1")
        if (rem_named != null) {
            if (rem_named.code == 42) {
                println("named1-view-ok")
            }
            println("named1-then")
        } else {
            println("named1-else-unreachable")
        }

        // 2. Direct if == null (hit enters else, miss enters then)
        if (m.remove("hit2") == null) {
            println("hit2-then-unreachable")
        } else {
            println("hit2-else")
        }
        if (m.remove("miss2") == null) {
            println("miss2-then")
        } else {
            println("miss2-else-unreachable")
        }

        // 3. Short-circuit && and ||
        if (m.remove("s1") != null && m.remove("s2") != null) {
            println("short-both-hit")
        }
        m["s3"] = Tracked("drop-s3", 1)
        if (m.remove("miss_short") != null && m.remove("s3") != null) {
            println("unreachable")
        } else {
            println("short-first-miss")
        }
        val s3_kept = m.withValue("s3", { it -> println("s3-kept") })
        if (s3_kept) {
            println("s3-kept-ok")
        }

        // 3b. Short-circuit ||
        m["o1"] = Tracked("drop-o1", 1)
        m["o2"] = Tracked("drop-o2", 1)
        if (m.remove("o1") != null || m.remove("o2") != null) {
            println("short-or-first-hit")
        }
        val o2_kept = m.withValue("o2", { it -> println("o2-kept") })
        if (o2_kept) {
            println("o2-kept-ok")
        }

        // 4. Two-branch function return
        val r1 = branch_return("r_hit")
        val r2 = branch_return("r_miss")

        // 5. Loop break and continue exits
        val l_res = loop_break_continue()
        if (r1 == 10 && r2 == 20 && l_res == 0) {
            println("map-condition-all-ok")
        }
    }"#;

    let mut sources = SourceMap::new();
    let text = format!("package p\n{source}");
    let (id, file) = parsed(&mut sources, "p/main.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
    let (name_env, type_env) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
    let entry = declaration(&names, "p", "main");
    let (program, entry) =
        lower_scalar_unit_with_entry(&sources, &inputs, &names, &type_env, &typed, &owned, entry)
            .expect("refined program lowers and verifies");
    let rendered = render_program(&program);
    assert_diagnostic!(
        rendered.contains("cond ") || rendered.contains("branch"),
        "program must contain conditional branching: {rendered}"
    );
    let _llvm =
        crate::llvm::render_verified_program_with_entry(&program, entry).expect("verified LLVM");

    // Native run & deterministic exact drop output verification
    let (stdout, code) = run(source);
    assert_eq!(code, Some(0));
    assert_eq!(
        stdout,
        concat!(
            "drop-hit1\n",
            "hit1-then\n",
            "miss1-else\n",
            "named1-view-ok\n",
            "named1-then\n",
            "drop-hit2\n",
            "hit2-else\n",
            "miss2-then\n",
            "drop-s1\n",
            "drop-s2\n",
            "short-both-hit\n",
            "short-first-miss\n",
            "s3-kept\n",
            "s3-kept-ok\n",
            "drop-o1\n",
            "short-or-first-hit\n",
            "o2-kept\n",
            "o2-kept-ok\n",
            "drop-r_hit\n",
            "ret-hit\n",
            "ret-miss\n",
            "drop-r_hit\n",
            "drop-c1\n",
            "loop-continue\n",
            "drop-b1\n",
            "loop-break\n",
            "map-condition-all-ok\n",
            "view-named1\n",
            "drop-s3\n",
            "drop-o2\n",
        )
    );
}

#[test]
fn refine_and_legacy_validation_gate_matrix_tests() {
    use crate::ssa::LoweringErrorKind;

    // Case 1a: Inout-only unit succeeds without entering refine-exclusive bypass.
    let inout_ok_source = r#"
    fun inc(inout n: Int): Unit {
        n = n + 1
    }
    fun main(): Unit {
        var x = 1
        inc(&x)
        if (x == 2) {
            println("inout-ok")
        }
    }
    "#;
    let ((program, entry), routed) = super::super::refine::observe_routing(|| {
        let mut sources = SourceMap::new();
        let text = format!("package p\n{inout_ok_source}");
        let (id, file) = parsed(&mut sources, "p/main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
        let (name_env, type_env) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
        let entry = declaration(&names, "p", "main");
        lower_scalar_unit_with_entry(&sources, &inputs, &names, &type_env, &typed, &owned, entry)
            .expect("inout-only unit lowers and verifies")
    });
    // Inout-only unit passes legacy whole-unit checks; inout functions still route to refine.
    assert!(routed.iter().any(|name| name.starts_with("koven.p.main.d")));
    assert!(routed.iter().any(|name| name.starts_with("koven.p.inc.d")));
    let _llvm =
        crate::llvm::render_verified_program_with_entry(&program, entry).expect("verified LLVM");
    let (stdout, code) = run(inout_ok_source);
    assert_eq!(code, Some(0));
    assert_eq!(stdout, "inout-ok\n");

    // Case 1b: The unsupported borrow binding retains its precise legacy diagnostic.
    let inout_reject_source = r#"
    class Holder(val label: String)
    fun read(view: String): Unit {}
    fun show(flag: Boolean): Unit {}
    fun change(inout n: Int): Boolean { n = 2; return true }
    fun borrow_part(h: Holder): borrow String from h = h.label
    fun scan(flag: Boolean): Unit {
        val root = Holder("a")
        var n = 1
        block {
            borrow val part = borrow_part(root)
            show(flag || change(&n))
            read(part)
        }
    }
    fun main(): Unit {
        scan(true)
    }
    "#;
    let mut sources = SourceMap::new();
    let text = format!("package p\n{inout_reject_source}");
    let (id, file) = parsed(&mut sources, "p/main.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
    let (name_env, type_env) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
    let entry = declaration(&names, "p", "main");
    let err =
        lower_scalar_unit_with_entry(&sources, &inputs, &names, &type_env, &typed, &owned, entry)
            .err()
            .expect("the legacy borrow binding must reject this inout call");
    assert_eq!(err.kind, LoweringErrorKind::UnsupportedNode);
    let span = err.span.expect("exact span of inout call");
    assert_eq!(sources.slice(span).unwrap(), "flag || change(&n)");

    // The retained legacy diagnostic agrees with the direct boundary check:
    let parsed_files = [&file];
    let view = lang_frontend::ownership_checking::owned_compilation_unit_view(
        &sources, &inputs, &names, &type_env, &typed, &owned,
    )
    .expect("view construction succeeds");
    let direct_stage_err = crate::ssa::unit_lower::validate_bindings(
        &parsed_files,
        view.names(),
        view.types(),
        view.ownership(),
        true,
    )
    .expect_err("the legacy boundary check rejects this construct");
    assert_eq!(direct_stage_err.kind, LoweringErrorKind::UnsupportedNode);
    assert_eq!(direct_stage_err.span, err.span);

    // Case 2: Unit with replace/swap field replacement routes past legacy check and runs successfully.
    let replace_ok_source = r#"
    class Box(var v: Int)
    fun main(): Unit {
        val b = Box(1)
        val old = replace(&b.v, 100)
        var opt: String? = "safe"
        if (opt != null && old == 1 && b.v == 100) {
            println("replace-field-ok")
        }
    }
    "#;
    let (stdout, code) = run(replace_ok_source);
    assert_eq!(code, Some(0));
    assert_eq!(stdout, "replace-field-ok\n");

    // Case 3: The original scalar helper now refines as well (SPEC-0454).
    let mixed_unit_source = r#"
    class Box(var v: Int)
    fun legacy_math_helper(x: Int, y: Int): Int {
        return x * 2 + y
    }
    fun main(): Unit {
        val b = Box(10)
        val old = replace(&b.v, 20)
        val res = legacy_math_helper(old, b.v)
        if (res == 40) {
            println("mixed-unit-ok")
        }
    }
    "#;
    let ((program, entry), routed) = super::super::refine::observe_routing(|| {
        let mut sources = SourceMap::new();
        let text = format!("package p\n{mixed_unit_source}");
        let (id, file) = parsed(&mut sources, "p/main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
        let (name_env, type_env) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
        let entry = declaration(&names, "p", "main");
        lower_scalar_unit_with_entry(&sources, &inputs, &names, &type_env, &typed, &owned, entry)
            .expect("mixed unit lowers and verifies")
    });
    // No source change is needed: both main and the supported linear helper now refine.
    assert!(routed.iter().any(|name| name.starts_with("koven.p.main.d")));
    assert!(
        routed
            .iter()
            .any(|name| name.starts_with("koven.p.legacy_math_helper.d")),
        "the original linear helper should use refine (SPEC-0454): {routed:?}"
    );
    let _llvm =
        crate::llvm::render_verified_program_with_entry(&program, entry).expect("verified LLVM");
    let (stdout, code) = run(mixed_unit_source);
    assert_eq!(code, Some(0));
    assert_eq!(stdout, "mixed-unit-ok\n");
}

#[test]
fn retired_ownership_primitive_boundary_tests() {
    use crate::ssa::LoweringErrorKind;

    // A nullable Copyable when now lets the ordinary route refine the whole function.
    let nullable_source = r#"
    fun replace_then_select(): Int {
        var x = 10
        val old = replace(&x, 20)
        val opt: Int? = 1
        val res = when (opt) {
            null -> 0
            else -> 1
        }
        return if (old == 10 && x == 20 && res == 1) 31 else 0
    }
    fun main(): Unit {
        if (replace_then_select() == 31) { println("ok") }
    }
    "#;
    let mut sources = SourceMap::new();
    let text = format!("package p\n{nullable_source}");
    let (id, file) = parsed(&mut sources, "p/main.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
    let (name_env, type_env) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
    let entry = declaration(&names, "p", "main");
    let ((program, _), routed) = crate::ssa::refine::observe_routing(|| {
        lower_scalar_unit_with_entry(&sources, &inputs, &names, &type_env, &typed, &owned, entry)
            .expect("the ordinary nullable when and replace share the migrated route")
    });
    assert!(
        routed
            .iter()
            .any(|name| name.contains(".replace_then_select."))
    );
    crate::llvm::render_verified_program(&program).expect("the replacement reaches verified LLVM");
    let output = crate::native_tests::emit_link_and_run(
        "refined-replace-select.ko",
        nullable_source,
        "main",
    );
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"ok\n");
    let error = crate::ssa::with_per_family_lowering(|| {
        lower_scalar_unit_with_entry(&sources, &inputs, &names, &type_env, &typed, &owned, entry)
    })
    .err()
    .expect("the same source still rejects the retired primitive on the forced route");
    assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
    assert_eq!(sources.slice(error.span.unwrap()), Ok("replace(&x, 20)"));

    // Case 2: Unit lowering with forced per-family lowering also rejects ownership_primitive at the exact call span.
    let primitive_source = r#"
    fun main(): Unit {
        var x = 10
        val old = replace(&x, 20)
        if (old == 10) {}
    }
    "#;
    let mut sources = SourceMap::new();
    let text = format!("package p\n{primitive_source}");
    let (id, file) = parsed(&mut sources, "p/main.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
    let (name_env, type_env) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
    let entry = declaration(&names, "p", "main");
    let err = crate::ssa::with_per_family_lowering(|| {
        lower_scalar_unit_with_entry(&sources, &inputs, &names, &type_env, &typed, &owned, entry)
    })
    .err()
    .expect("retired ownership_primitive in legacy lowering must reject");
    assert_eq!(err.kind, LoweringErrorKind::UnsupportedNode);
    let span = err.span.expect("exact span of replace call");
    assert_eq!(sources.slice(span).unwrap(), "replace(&x, 20)");

    // Case 3: Positive verification: refine correctly handles replace with RHS early control transfer
    // (return, break, continue) and performs deterministic cleanup of enclosing MoveOnly resources.
    let rhs_move_only_cleanup_source = r#"
    class Res(val name: String) {
        deinit() {
            println(this.name)
        }
    }

    fun test_return_cleanup(flag: Boolean): Int {
        val res = Res("drop-ret")
        var a = 1
        var b = 2
        val old = replace(&a, if (flag) { return 42 } else { b + 10 })
        return a + old
    }

    fun test_loop_cleanup(): Int {
        var count = 0
        while (count < 2) {
            val loop_res = Res("drop-loop")
            var a = 10
            count = count + 1
            val old = replace(&a, if (count == 1) { continue } else { 20 })
            if (old == 10 && a == 20) {
                println("loop-normal-end")
            }
        }
        return count
    }

    fun test_break_cleanup(): Int {
        var count = 0
        while (count < 3) {
            val break_res = Res("drop-break")
            var a = 10
            count = count + 1
            val old = replace(&a, if (count == 2) { break } else { 30 })
        }
        return count
    }

    fun main(): Unit {
        val r1 = test_return_cleanup(true)
        val r2 = test_return_cleanup(false)
        val l1 = test_loop_cleanup()
        val l2 = test_break_cleanup()
        if (r1 == 42 && r2 == 13 && l1 == 2 && l2 == 2) {
            println("rhs-cleanup-all-ok")
        }
    }
    "#;
    let (stdout, code) = run(rhs_move_only_cleanup_source);
    assert_eq!(code, Some(0));
    assert_eq!(
        stdout,
        concat!(
            "drop-ret\n",
            "drop-ret\n",
            "drop-loop\n",
            "loop-normal-end\n",
            "drop-loop\n",
            "drop-break\n",
            "drop-break\n",
            "rhs-cleanup-all-ok\n",
        )
    );
}

#[test]
fn retired_enum_when_non_null_assertion_and_mutable_list_boundary_tests() {
    use crate::ssa::LoweringErrorKind;

    for (source, expected_slice) in [
        (
            "enum class Shape { Circle(r: Int), Point }\nfun main(): Unit { val s = Shape.Circle(2) }",
            "Shape.Circle(2)",
        ),
        (
            "enum class Shape { Circle(r: Int), Point }\nfun main(s: Shape): Boolean = s is Shape.Circle",
            "s is Shape.Circle",
        ),
        ("class Node()\nfun main(own n: Node?): Node = n!!", "n!!"),
        (
            "fun main(): Unit { var xs = mutableListOf<Int>(); xs.add(1) }",
            "xs.add(1)",
        ),
        (
            "fun main(): Unit { var xs = mutableListOf<Int>(); xs.clear() }",
            "xs.clear()",
        ),
        (
            "fun main(): Int { var xs = mutableListOf<Int>(); return xs.removeAt(0) }",
            "xs.removeAt(0)",
        ),
        (
            "fun main(): Int { var xs = mutableListOf<Int>(); return xs.removeFirst() }",
            "xs.removeFirst()",
        ),
        (
            "fun main(): Int { var xs = mutableListOf<Int>(); return xs.removeLast() }",
            "xs.removeLast()",
        ),
        (
            "fun main(): Unit { var xs = mutableListOf<Int>(); xs.insertAt(0, 1) }",
            "xs.insertAt(0, 1)",
        ),
    ] {
        let mut sources = SourceMap::new();
        let text = format!("package p\n{source}");
        let (id, file) = parsed(&mut sources, "p/main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
        let (name_env, type_env) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
        let entry = declaration(&names, "p", "main");
        let err = crate::ssa::with_per_family_lowering(|| {
            lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &type_env, &typed, &owned, entry,
            )
        })
        .err()
        .unwrap_or_else(|| {
            panic!("expected UnsupportedNode under per-family lowering for: {source}")
        });
        assert_eq!(err.kind, LoweringErrorKind::UnsupportedNode, "{source}");
        let span = err.span.expect("exact rejection span");
        assert_eq!(sources.slice(span).unwrap(), expected_slice, "{source}");
    }
}

#[test]
fn retired_deinit_borrow_and_heap_nullable_if_boundary_tests() {
    use crate::ssa::LoweringErrorKind;

    for (source, expected_slice) in [
        (
            "class Inner(val text: String)\nclass Outer(val inner: Inner) { deinit() { println(this.inner.text) } }\nfun main(): Unit { val o = Outer(Inner(\"x\")) }",
            "this.inner",
        ),
        (
            "class Inner(val code: Int)\nclass Outer(val inner: Inner) { deinit() { if (this.inner.code == 1) {} } }\nfun main(): Unit { val o = Outer(Inner(1)) }",
            "this.inner.code",
        ),
        (
            "class Node(val code: Int)\nfun inspect(n: Node): Unit {}\nfun main(own n: Node?): Unit { if (n != null) { inspect(n) } }",
            "n",
        ),
    ] {
        let mut sources = SourceMap::new();
        let text = format!("package p\n{source}");
        let (id, file) = parsed(&mut sources, "p/main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
        let (name_env, type_env) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
        let entry = declaration(&names, "p", "main");
        let err = crate::ssa::with_per_family_lowering(|| {
            lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &type_env, &typed, &owned, entry,
            )
        })
        .err()
        .unwrap_or_else(|| panic!("expected rejection under per-family lowering for: {source}"));
        assert!(
            matches!(
                err.kind,
                LoweringErrorKind::UnsupportedNode | LoweringErrorKind::MissingFact
            ),
            "{source}: {err:?}"
        );
        let span = err.span.expect("exact rejection span");
        assert_eq!(sources.slice(span).unwrap(), expected_slice, "{source}");
    }
}

#[test]
fn retired_inout_receiver_delegation_object_and_destructuring_boundary_tests() {
    use crate::ssa::LoweringErrorKind;

    for (source, expected_slice) in [
        (
            "class Counter(var item: Int) {\n    inout fun set(own next: Int): Unit { this.item = next }\n}\nfun main(): Unit { var c = Counter(1); c.set(2) }",
            "set",
        ),
        (
            "interface Readable { fun read(): Int }\nclass Reader: Readable { override fun read(): Int = 7 }\nclass Host(val delegate: Reader): Readable by delegate {}\nfun main(): Int { val h = Host(Reader()); return h.read() }",
            "h.read()",
        ),
        (
            "object Registry { fun ping(): Int = 7 }\nfun main(): Int = Registry.ping()",
            "Registry",
        ),
        (
            "value class Pair(val a: Int, val b: Int)\nfun main(): Int { val (b, a) = Pair(1, 2); return a + b }",
            "val (b, a) = Pair(1, 2)",
        ),
    ] {
        let mut sources = SourceMap::new();
        let text = format!("package p\n{source}");
        let (id, file) = parsed(&mut sources, "p/main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
        let (name_env, type_env) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
        let entry = declaration(&names, "p", "main");
        let err = crate::ssa::with_per_family_lowering(|| {
            lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &type_env, &typed, &owned, entry,
            )
        })
        .err()
        .unwrap_or_else(|| panic!("expected rejection under per-family lowering for: {source}"));
        assert!(
            matches!(
                err.kind,
                LoweringErrorKind::UnsupportedNode | LoweringErrorKind::MissingFact
            ),
            "{source}: {err:?}"
        );
        let span = err.span.expect("exact rejection span");
        assert_eq!(sources.slice(span).unwrap(), expected_slice, "{source}");
    }
}

#[test]
fn retired_string_clone_box_value_field_borrow_and_when_boundary_tests() {
    use crate::ssa::LoweringErrorKind;

    for (source, expected_slice) in [
        ("fun main(): Int = 1.inv()", "1.inv()"),
        (
            "value class Token(val item: Int)\nfun main(): Box<Token> = Box(Token(9))",
            "Box(Token(9))",
        ),
        (
            "value class Holder(val text: String)\nfun inspect(text: String): Unit {}\nfun observe(holder: Holder): Unit { inspect(holder.text) }\nfun main(): Unit { val h = Holder(\"a\"); observe(h) }",
            "holder.text",
        ),
        (
            "fun main(flag: Boolean): Int = when {\n    flag -> 1\n    else -> 2\n}",
            "when {\n    flag -> 1\n    else -> 2\n}",
        ),
    ] {
        let mut sources = SourceMap::new();
        let text = format!("package p\n{source}");
        let (id, file) = parsed(&mut sources, "p/main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
        let (name_env, type_env) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
        let entry = declaration(&names, "p", "main");
        let err = crate::ssa::with_per_family_lowering(|| {
            lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &type_env, &typed, &owned, entry,
            )
        })
        .err()
        .unwrap_or_else(|| panic!("expected rejection under per-family lowering for: {source}"));
        assert!(
            matches!(
                err.kind,
                LoweringErrorKind::UnsupportedNode | LoweringErrorKind::MissingFact
            ),
            "{source}: {err:?}"
        );
        let span = err.span.expect("exact rejection span");
        assert_eq!(sources.slice(span).unwrap(), expected_slice, "{source}");
    }
}

#[test]
fn retired_numeric_for_runtime_container_map_get_and_consume_boundary_tests() {
    use crate::ssa::LoweringErrorKind;

    for (source, expected_slice) in [
        (
            "fun main(r: IntRange): Unit { for (i in r) { val copy = i } }",
            "for (i in r) { val copy = i }",
        ),
        (
            "fun main(): Array<Int> = Array<Int>(2, { index -> index })",
            "Array<Int>(2, { index -> index })",
        ),
        (
            "fun main(): Unit { val m = mapOf<Int, Int>(); val v = m.get(1) }",
            "m.get(1)",
        ),
        (
            "fun main(): Map<Int, Int> { val m = mutableMapOf<Int, Int>(); return m.consume() }",
            "m.consume()",
        ),
    ] {
        let mut sources = SourceMap::new();
        let text = format!("package p\n{source}");
        let (id, file) = parsed(&mut sources, "p/main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
        let (name_env, type_env) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
        let entry = declaration(&names, "p", "main");
        let err = crate::ssa::with_per_family_lowering(|| {
            lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &type_env, &typed, &owned, entry,
            )
        })
        .err()
        .unwrap_or_else(|| panic!("expected rejection under per-family lowering for: {source}"));
        assert_eq!(err.kind, LoweringErrorKind::UnsupportedNode, "{source}");
        let span = err.span.expect("exact rejection span");
        assert_eq!(sources.slice(span).unwrap(), expected_slice, "{source}");
    }
}

#[test]
fn retired_known_function_shared_capture_callable_view_and_container_element_boundary_tests() {
    use crate::ssa::LoweringErrorKind;

    for (source, expected_slice) in [
        (
            "fun step(index: Int): Int = index\nfun apply(cb: (Int) -> Int): Int = 0\nfun main(): Int = apply(step)",
            "step",
        ),
        (
            "class Boxed(val text: String)\nfun main(): Unit { val b = Boxed(\"a\"); val f = { println(b.text) } }",
            "b",
        ),
        (
            "fun apply(action: () -> Int): Int = 0\nfun main(): Int { val f = { 7 }; return apply(f) }",
            "f",
        ),
        (
            "fun main(): Int { val xs = listOf(1, 2); return xs[0] }",
            "xs[0]",
        ),
        (
            "fun main(): Unit { var xs = mutableListOf<Int>(); xs[0] = 1 }",
            "xs[0] = 1",
        ),
    ] {
        let mut sources = SourceMap::new();
        let text = format!("package p\n{source}");
        let (id, file) = parsed(&mut sources, "p/main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
        let (name_env, type_env) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
        let entry = declaration(&names, "p", "main");
        let err = crate::ssa::with_per_family_lowering(|| {
            lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &type_env, &typed, &owned, entry,
            )
        })
        .err()
        .unwrap_or_else(|| panic!("expected rejection under per-family lowering for: {source}"));
        assert_eq!(err.kind, LoweringErrorKind::UnsupportedNode, "{source}");
        let span = err.span.expect("exact rejection span");
        assert_eq!(sources.slice(span).unwrap(), expected_slice, "{source}");
    }
}

#[test]
fn retired_borrow_result_rc_operation_string_clone_and_captured_closure_boundary_tests() {
    use crate::ssa::LoweringErrorKind;

    for (source, expected_slice) in [
        (
            "class Boxed(val text: String)\nfun pick(source: Boxed): borrow String from source = source.text\nfun use_str(s: String): Unit {}\nfun main(): Unit { val b = Boxed(\"a\"); use_str(pick(b)) }",
            "fun pick(source: Boxed): borrow String from source = source.text",
        ),
        (
            "class Boxed(val text: String)\nfun main(): Unit { val b = Boxed(\"a\"); borrow val t = b.text }",
            "borrow val t = b.text",
        ),
        (
            "fun main(): Int { val r = Rc(7); val s = r.share(); return r.value + s.value }",
            "r.share()",
        ),
        (
            "fun main(): String { val s = \"hi\"; return s.clone() }",
            "s.clone()",
        ),
        ("fun main(): Unit { val x = 7; val f = { x } }", "x"),
        (
            "class Holder(val value: Int)\nfun main(own initial: Holder?): Int { var current: Holder? = initial; while (current != null) { return current.value }; return 0 }",
            "current.value",
        ),
        (
            "fun main(m: Map<Int, Int>): Unit { for ((k, v) in m) { val x = v } }",
            "for ((k, v) in m) { val x = v }",
        ),
        (
            "fun main(): Unit { var m: MutableMap<Int, Int>? = mutableMapOf<Int, Int>(); if (m != null) { val copy = m.consume() } }",
            "m.consume()",
        ),
        (
            "fun main(own m: Map<Int, Int>?): Unit { if (m != null) { val n = m.size } }",
            "m.size",
        ),
        (
            "fun main(): Unit { var m = mutableMapOf<Int, Int>(); val removed = m.remove(1) }",
            "m.remove(1)",
        ),
        ("fun main(): Int { val f = { 7 }; return f() }", "f()"),
        (
            "fun main(): Unit { val f = { println(\"hi\") } }",
            "{ println(\"hi\") }",
        ),
    ] {
        let mut sources = SourceMap::new();
        let text = format!("package p\n{source}");
        let (id, file) = parsed(&mut sources, "p/main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
        let (name_env, type_env) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
        let entry = declaration(&names, "p", "main");
        let err = crate::ssa::with_per_family_lowering(|| {
            lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &type_env, &typed, &owned, entry,
            )
        })
        .err()
        .unwrap_or_else(|| panic!("expected rejection under per-family lowering for: {source}"));
        assert_eq!(err.kind, LoweringErrorKind::UnsupportedNode, "{source}");
        let span = err.span.expect("exact rejection span");
        assert_eq!(sources.slice(span).unwrap(), expected_slice, "{source}");
    }
}

#[test]
fn refined_field_borrow_binding_does_not_depend_on_an_uncalled_swap() {
    let source = r#"
        class Boxed(val text: String)
        fun main(): Unit {
            val b = Boxed("hi")
            borrow val text = b.text
            println(text)
            return
        }
    "#;
    let sibling = r#"
        fun unrelated(): Unit {
            var a = 1
            var b = 2
            swap(&a, &b)
        }
    "#;
    for source in [format!("{source}{sibling}"), source.to_owned()] {
        let (stdout, code) = run(&source);
        assert_eq!(code, Some(0));
        assert_eq!(stdout, "hi\n");
    }
}

#[test]
fn legacy_root_map_borrow_binding_does_not_depend_on_an_uncalled_swap() {
    let fixture = include_str!("../../../tests/fixtures/map-provider-scope-0331/P05-for.ko");
    let source = fixture.replace("fun entry()", "fun main()").replace(
        "Unit{borrow val alias",
        "Unit{if(flag){println(\"prefix\")};borrow val alias",
    );
    let sibling = "\nfun unrelated(): Unit { var a = 1; var b = 2; swap(&a, &b) }";
    for source in [format!("{source}{sibling}"), source] {
        let (stdout, code) = run(&source);
        assert_eq!(code, Some(0));
        assert_eq!(
            stdout,
            "argument\nfactory\nprefix\nkey\nvalue\nargument\nfactory\nkey\nvalue\n"
        );
    }
}

#[test]
fn refined_temporary_map_when_for_does_not_depend_on_an_uncalled_swap() {
    let source = r#"
        fun create(key: String): Map<String, String> {
            var map = mutableMapOf<String, String>()
            map.put(key.clone(), "value")
            return map.consume()
        }
        fun scan(flag: Boolean): Unit {
            val marker = "entry".clone()
            for ((key, value) in when (flag) {
                true -> create("left")
                false -> create("right")
            }) {
                println(key)
                println(value)
            }
            println(marker)
        }
        fun main(): Unit { scan(true); scan(false) }
    "#;
    let sibling = "\nfun unrelated(): Unit { var a = 1; var b = 2; swap(&a, &b) }";
    for source in [format!("{source}{sibling}"), source.to_owned()] {
        let (stdout, code) = run(&source);
        assert_eq!(code, Some(0));
        assert_eq!(stdout, "left\nvalue\nentry\nright\nvalue\nentry\n");
    }
}

#[test]
fn map_provider_capability_is_checked_at_the_reached_for() {
    // 具名对象的字段已可遍历（SPEC-1520）；临时对象的字段仍不支持，用来检查拒绝只发生在可达处。
    let provider = r#"
        class Holder(val entries: Map<String, String>)
        fun make(): Holder { return Holder(mapOf<String, String>()) }
        fun scan(): Unit {
            for ((key, value) in make().entries) {
                println(key)
                println(value)
            }
        }
    "#;
    let sibling = "\nfun unrelated(): Unit { var a = 1; var b = 2; swap(&a, &b) }";
    for suffix in ["", sibling] {
        let unreachable = format!("{provider}\nfun main(): Unit {{ println(\"entry\") }}{suffix}");
        let (stdout, code) = run(&unreachable);
        assert_eq!(code, Some(0));
        assert_eq!(stdout, "entry\n");

        let text = format!("package p\n{provider}\nfun main(): Unit {{ scan() }}{suffix}");
        let mut sources = SourceMap::new();
        let (source, file) = parsed(&mut sources, "p/main.ko", &text);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &file)];
        let (name_env, type_env) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
        let entry = declaration(&names, "p", "main");
        let error = lower_scalar_unit_with_entry(
            &sources, &inputs, &names, &type_env, &typed, &owned, entry,
        )
        .err()
        .expect("reached temporary field provider is unsupported");
        assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
        assert!(
            sources
                .slice(error.span.expect("Map for origin"))
                .unwrap()
                .starts_with("for ((key, value) in make().entries)")
        );
    }
}
