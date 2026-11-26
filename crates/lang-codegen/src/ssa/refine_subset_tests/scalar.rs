//! SPEC-0454: the new trigger changes routing, not scalar semantics or caller authority.
use super::*;
use crate::{ssa::model::FunctionId, test_support::diagnostics::assert_eq_diagnostic};

#[test]
fn linear_scalar_functions_refine_without_another_family_trigger() {
    let mut sources = vec![
        "fun f(): Int = 1".to_owned(),
        "fun f(own x: Int): Int = x + 1".to_owned(),
        "fun f(x: Long): Long = -x".to_owned(),
        "fun f(b: Boolean): Boolean = !b".to_owned(),
        "fun f(x: Int): Boolean = x >= 1".to_owned(),
        "fun f(): Unit {}".to_owned(),
        "fun f(): Unit { return }".to_owned(),
        "fun f(x: Int): Int { var total = x; val next = total + 1; total = next; return total }"
            .to_owned(),
    ];
    for ty in [
        "Byte", "Short", "Int", "Long", "UByte", "UShort", "UInt", "ULong",
    ] {
        let suffix = if ty.starts_with('U') { "u" } else { "" };
        sources.push(format!(
            "fun f(x: {ty}): {ty} {{ val one: {ty} = 1{suffix}; return (x + one) }}"
        ));
    }
    for source in sources {
        let (result, routed) = route(&source);
        let program = result.unwrap_or_else(|error| panic!("{source}: {error:?}"));
        assert!(
            routed,
            "a supported linear scalar body must refine: {source}"
        );
        crate::ssa::verify::verify_program(&program).expect("complete SSA/ownership verifier");
        crate::llvm::render_verified_program(&program).expect("scalar LLVM verifies");
    }
}

#[test]
fn scalar_calls_and_control_flow_refine_without_another_trigger() {
    for source in [
        "fun g(): Int = 1\nfun f(): Int = g()",
        "fun f(c: Boolean): Int = if (c) 1 else 0",
        "fun f(a: Boolean, b: Boolean): Boolean = a && b",
        "fun f(): Int { var i = 0; while (i < 2) { i = i + 1 }; return i }",
    ] {
        let (result, routed) = route(source);
        let program =
            result.unwrap_or_else(|error| panic!("scalar source failed: {source}: {error:?}"));
        assert!(routed, "scalar call/control must refine: {source}");
        crate::ssa::verify::verify_program(&program).expect("complete SSA/ownership verifier");
        crate::llvm::render_verified_program(&program).expect("scalar LLVM verifies");
    }
}

#[test]
fn scalar_trigger_preserves_non_scalar_signature_boundaries() {
    for source in [
        "class Token()\nfun f(t: Token): Int = 1",
        "fun f(s: String): Int = 1",
        "fun f(own s: String): Int = 1",
    ] {
        let (result, routed) = route(source);
        let program =
            result.unwrap_or_else(|error| panic!("existing source failed: {source}: {error:?}"));
        assert!(
            !routed,
            "the scalar-only trigger must not widen non-scalar signatures: {source}"
        );
        crate::llvm::render_verified_program(&program).expect("existing path still verifies");
    }
}

#[test]
fn non_scalar_signatures_project_routing_and_native_output_are_stable() {
    let helper = "class Token(val id: Int)\n\
                  fun borrow_token(t: Token): Int = 1\n\
                  fun borrow_str(s: String): Int = 2\n\
                  fun own_str(own s: String): Int = 3";
    let consumer = "fun main(): Unit { if (borrow_token(Token(1)) + borrow_str(\"a\") + own_str(\"b\".clone()) == 6) { println(\"non-scalar-sig-ok\") } }";
    let mut expected = None;
    for reverse in [false, true] {
        let (program, _, routed) = lower_project(helper, consumer, reverse);
        for name in [
            "koven.p.borrow_token.d",
            "koven.p.borrow_str.d",
            "koven.p.own_str.d",
        ] {
            assert!(
                !routed.iter().any(|r| r.starts_with(name)),
                "{name}: {routed:?}"
            );
        }
        crate::ssa::verify::verify_program(&program).expect("complete SSA/ownership verifier");
        let llvm = crate::llvm::render_verified_program(&program).expect("non-scalar project LLVM");
        let actual = (render_program(&program), llvm);
        if let Some(expected) = &expected {
            assert_eq_diagnostic!(expected, &actual, "input order must not change output");
        }
        expected = Some(actual);
    }
    let source = format!("{helper}\n{consumer}");
    let run = crate::native_tests::emit_link_and_run("non_scalar_sig.ko", &source, "main");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"non-scalar-sig-ok\n");
}

/// Keeps the real validated Unit boundary and ordinary routing for two source files.
fn lower_project(
    helper: &str,
    consumer: &str,
    reverse: bool,
) -> (Program, FunctionId, Vec<String>) {
    let mut sources = SourceMap::new();
    let (helper_id, helper_file) =
        parsed(&mut sources, "p/helper.ko", &format!("package p\n{helper}"));
    let (main_id, main_file) = parsed(&mut sources, "p/main.ko", &format!("package p\n{consumer}"));
    let mut inputs = [
        SourceUnitInput::new("root", "p/helper.ko", helper_id, &helper_file),
        SourceUnitInput::new("root", "p/main.ko", main_id, &main_file),
    ];
    if reverse {
        inputs.reverse();
    }
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    let entry = declaration(&names, "p", "main");
    let (result, routed) = observe_routing(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &type_environment,
            &typed,
            &owned,
            entry,
        )
    });
    let (program, root) = result.expect("original project must lower through the normal Unit gate");
    (program, root, routed)
}

#[test]
fn generic_scalar_instance_and_caller_refine_without_another_trigger() {
    for sibling in [
        "",
        "\nfun uncalled(own x: Int?): Int = if (x == null) 0 else 1",
    ] {
        let mut expected = None;
        for reverse in [false, true] {
            let (program, _, routed) = lower_project(
                &format!("fun <T> identity(own x: T): T = x{sibling}"),
                "fun main(): Int = identity<Int>(1)",
                reverse,
            );
            assert!(
                routed.iter().any(|name| name.contains(".identity.")),
                "generic scalar instance must refine: {routed:?}"
            );
            assert!(
                routed.iter().any(|name| name.starts_with("koven.p.main.d")),
                "generic scalar caller must refine: {routed:?}"
            );
            assert!(
                !routed
                    .iter()
                    .any(|name| name.starts_with("koven.p.uncalled.d"))
            );
            crate::ssa::verify::verify_program(&program).expect("complete SSA/ownership verifier");
            let llvm = crate::llvm::render_verified_program(&program)
                .expect("generic scalar LLVM verifies");
            let actual = (render_program(&program), llvm);
            if let Some(expected) = &expected {
                assert_eq_diagnostic!(
                    expected,
                    &actual,
                    "input order must not change generic scalar output"
                );
            }
            expected = Some(actual);
        }
    }
}

#[test]
fn scalar_calls_control_and_generic_execute_through_the_native_entry() {
    let source = "fun <T> identity(own x: T): T = x\n                  fun step(n: Int): Int = if (n > 0 && n < 10) identity<Int>(n + 1) else 0\n                  fun sum_to(limit: Int): Int { var i = 0; var total = 0; while (i < limit) { i = i + 1; total = total + step(i) }; return total }\n                  fun main(): Unit { if (sum_to(3) == 9) { println(\"scalar-control-generic-ok\") } }";
    let (run, routed) = observe_routing(|| {
        crate::native_tests::emit_link_and_run("scalar_control_generic.ko", source, "main")
    });
    for name in [".identity.", ".step.d", ".sum_to.d"] {
        assert!(
            routed.iter().any(|entry| entry.contains(name)),
            "expected {name} in routed: {routed:?}"
        );
    }
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"scalar-control-generic-ok\n");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn scalar_project_routing_native_output_and_sibling_isolation_are_stable() {
    use std::process::Command;

    let helper = "fun f(x: Int): Int { var total = x; val next = total + 1; total = next; return total }\n\
                  fun flipped(b: Boolean): Boolean = !b";
    let consumer = "fun main(): Unit { if (f(40) == 41 && flipped(false)) { println(\"linear-project-ok\") } }";
    for sibling in [
        "",
        "\nfun uncalled(own x: Int?): Int = if (x == null) 0 else 1",
    ] {
        // Adding a declaration may renumber main's source symbol. Compare full IR for
        // identical source bytes; sibling isolation requires the same route and native result.
        let mut expected = None;
        for reverse in [false, true] {
            let (program, root, routed) =
                lower_project(&format!("{helper}{sibling}"), consumer, reverse);
            for name in ["koven.p.f.d", "koven.p.flipped.d"] {
                assert!(
                    routed.iter().any(|routed| routed.starts_with(name)),
                    "{name}: {routed:?}"
                );
            }
            assert!(
                !routed
                    .iter()
                    .any(|name| name.starts_with("koven.p.uncalled.d"))
            );
            let rendered = render_program(&program);
            let llvm = crate::llvm::render_verified_program_with_entry(&program, root)
                .expect("project SSA/ownership and LLVM verify");
            let actual = (rendered, llvm.clone());
            if let Some(expected) = &expected {
                assert_eq_diagnostic!(
                    expected,
                    &actual,
                    "input order must not change output for identical source bytes"
                );
            }
            expected = Some(actual);

            let directory = crate::native_tests::TestDirectory::create();
            let ir = directory.join("program.ll");
            let executable = directory.join("program");
            std::fs::write(&ir, llvm).expect("write verified LLVM");
            let linked = Command::new(crate::test_support::clang())
                .arg(&ir)
                .arg("-o")
                .arg(&executable)
                .output()
                .expect("clang launches");
            assert!(linked.status.success(), "{linked:?}");
            let run = Command::new(&executable)
                .output()
                .expect("project executable launches");
            assert!(run.status.success(), "{run:?}");
            assert_eq!(run.stdout, b"linear-project-ok\n");
            assert!(run.stderr.is_empty(), "{run:?}");
        }
    }
}

#[test]
fn scalar_widths_and_boolean_results_execute_through_the_native_entry() {
    let mut source = "fun flipped(b: Boolean): Boolean = !b\n".to_owned();
    let mut conditions = Vec::new();
    let mut arguments = String::new();
    for ty in [
        "Byte", "Short", "Int", "Long", "UByte", "UShort", "UInt", "ULong",
    ] {
        let suffix = if ty.starts_with('U') { "u" } else { "" };
        source.push_str(&format!(
            "fun step_{ty}(x: {ty}): {ty} {{ val one: {ty} = 1{suffix}; return x + one }}\n"
        ));
        arguments.push_str(&format!(
            "val input_{ty}: {ty} = 40{suffix}; val expected_{ty}: {ty} = 41{suffix}\n"
        ));
        conditions.push(format!("step_{ty}(input_{ty}) == expected_{ty}"));
    }
    source.push_str(&format!(
        "fun main(): Unit {{ {arguments}if ({} && flipped(false)) {{ println(\"linear-scalars-ok\") }} }}",
        conditions.join(" && "),
    ));
    let run = crate::native_tests::emit_link_and_run("linear_scalars.ko", &source, "main");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"linear-scalars-ok\n");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
#[cfg(unix)]
fn scalar_checked_arithmetic_still_aborts_instead_of_wrapping_or_dividing_by_zero() {
    use std::os::unix::process::ExitStatusExt;

    for (expression, argument) in [
        ("x + 1", "2147483647"),
        ("1 / x", "0"),
        ("x / -1", "-2147483648"),
    ] {
        let source = format!(
            "fun f(x: Int): Int = {expression}\n\
             fun main(): Unit {{ val result = f({argument}); println(\"unexpected-normal-exit\") }}"
        );
        let (result, routed) = route(&source);
        result.expect("checked scalar source verifies");
        assert!(routed, "the test must exercise refined checked arithmetic");
        let run = crate::native_tests::emit_link_and_run("linear_abort.ko", &source, "main");
        assert_eq!(
            run.status.signal(),
            Some(6),
            "checked arithmetic must SIGABRT: {run:?}"
        );
        assert!(
            run.stdout.is_empty(),
            "normal successor must not execute: {run:?}"
        );
    }
}

#[test]
fn refined_linear_and_legacy_branch_helpers_coexist_in_the_native_program() {
    let source = "fun linear(x: Int): Int = x + 1\n\
                  fun compat_tag(s: String): Int = 1\n\
                  fun main(): Unit {\n\
                      var marker: Int = 0\n\
                      val previous = replace(&marker, 1)\n\
                      if (previous == 0 && marker == 1 && linear(40) == 41 && compat_tag(\"ok\") == 1) { println(\"mixed-linear-ok\") }\n\
                  }";
    let (run, routed) = observe_routing(|| {
        crate::native_tests::emit_link_and_run("mixed_linear.ko", source, "main")
    });
    assert!(
        routed.iter().any(|name| name.contains(".linear.d")),
        "{routed:?}"
    );
    assert!(
        !routed.iter().any(|name| name.contains(".compat_tag.d")),
        "{routed:?}"
    );
    assert!(
        routed.iter().any(|name| name.contains(".main.d")),
        "main must refine to cover refined-to-compatibility calls: {routed:?}"
    );
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"mixed-linear-ok\n");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn uncalled_sibling_locals_do_not_pollute_linear_scalar_type_demands() {
    let source = "fun f(): Int = 1";
    let (baseline, routed) = route(source);
    assert!(routed);
    let baseline = baseline.expect("baseline scalar source lowers");
    let expected = render_program(&baseline);
    for sibling in [
        "fun dead(): Unit { val text = \"unused\" }",
        "fun dead(): Unit { val wide: Long = 1 }",
    ] {
        let (program, routed) = route(&format!("{source}\n{sibling}"));
        assert!(routed);
        let program = program.expect("unused local cannot affect the reachable scalar body");
        assert_eq!(program.modules[0].functions.len(), 1);
        assert_eq_diagnostic!(
            expected,
            render_program(&program),
            "unused String/Long locals must not register runtime types in the reachable program"
        );
        crate::llvm::render_verified_program(&program).expect("unpolluted scalar LLVM verifies");
    }
}

#[test]
fn test_only_forced_per_family_control_is_preserved() {
    let source = "fun f(x: Int): Int = x + 1";
    let (result, routed) = crate::ssa::refine::with_per_family_lowering(|| route(source));
    assert!(
        !routed,
        "test-only override still selects the legacy control"
    );
    let program = result.expect("the scalar legacy control remains executable");
    crate::llvm::render_verified_program(&program).expect("forced control LLVM verifies");
}

#[test]
fn nested_primitive_range_view_consumption_routes_and_verifies_in_refine() {
    let source = r#"
    fun head_view(xs: List<Int>, n: Int): View<Int> from xs = rangeView(xs, 0, n)
    fun nested_slice(parent: View<Int>): View<Int> from parent = rangeView(parent, 0, 2)
    fun sum_view(v: View<Int>): Int {
        var total = 0
        for (x in v) { total = total + x }
        return total
    }
    fun main(): Int {
        val xs = listOf(10, 20, 30, 40, 50)
        borrow val a = rangeView(rangeView(xs, 1, 4), 0, 2)
        borrow val b = rangeView(head_view(xs, 4), 1, 3)
        var acc = sum_view(a) + sum_view(b)
        for (x in rangeView(rangeView(xs, 1, 5), 1, 3)) {
            acc = acc + x
        }
        acc = acc + sum_view(rangeView(rangeView(xs, 0, 4), 1, 3))
        borrow val c = nested_slice(a)
        acc = acc + sum_view(c)
        return acc
    }"#;
    let mut sources = SourceMap::new();
    let text = format!(
        "package p\n{source}\nfun native_entry(): Unit {{ if (main() == 270) {{ println(\"270\") }} else {{ println(\"wrong range value\") }} }}"
    );
    let (id, file) = parsed(&mut sources, "p/main.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
    let (name_environment, mut type_environment) = standard_environments();
    type_environment
        .authorize_range_source(&sources, id)
        .unwrap();
    type_environment
        .authorize_range_extension_source(&sources, id)
        .unwrap();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    let entry = declaration(&names, "p", "main");
    let (res, routed) = observe_routing(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &type_environment,
            &typed,
            &owned,
            entry,
        )
    });
    let (program, _) = res.expect("nested primitive rangeView must lower and verify");
    for name in [
        "koven.p.main.d",
        "koven.p.nested_slice.d",
        "koven.p.head_view.d",
    ] {
        assert!(
            routed.iter().any(|r| r.starts_with(name)),
            "{name} must route to refine: {routed:?}"
        );
    }
    let llvm = crate::llvm::render_verified_program(&program)
        .expect("verified LLVM for nested primitive rangeView");
    assert!(!llvm.is_empty());

    // Half-open slices: a=20+30, b=20+30, loop=30+40,
    // direct argument=20+30, c=20+30; total=270, not a truncated exit code.
    let native_entry = declaration(&names, "p", "native_entry");
    let (native_program, root) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        native_entry,
    )
    .expect("the unchanged range computation reaches a value-checking entry");
    let native_llvm = crate::llvm::render_verified_program_with_entry(&native_program, root)
        .expect("native range result SSA and LLVM verify");
    let directory = crate::native_tests::TestDirectory::create();
    let ir = directory.join("program.ll");
    let executable = directory.join("program");
    std::fs::write(&ir, native_llvm).expect("write verified LLVM");
    let linked = std::process::Command::new(crate::test_support::clang())
        .arg(&ir)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("clang launches");
    assert!(linked.status.success(), "{linked:?}");
    let run = std::process::Command::new(&executable)
        .output()
        .expect("nested range executable launches");
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"270\n");
}

#[test]
fn borrowed_map_alias_routes_without_local_map_operations() {
    // Keep the Map family trigger in readSize, not in f. The route helper
    // specifically checks the real caller f, never a sibling's route.
    assert_refines_map_route(
        "fun readSize(m: Map<String, Int>): Int = m.size\nfun f(m: Map<String, Int>): Int { borrow val alias = m; return readSize(alias) }",
    );
}

#[test]
fn reassigned_nullable_map_loop_routes_without_construction_or_size() {
    // A Boolean loop avoids an integer arithmetic trigger. The outer null
    // proof is invalidated by assigning null; verify the post-loop comparison
    // rather than triggering refine through a new Map or its size.
    let source = r#"fun f(own xs: MutableMap<String, Int>?, run: Boolean): Boolean {
            var cur: MutableMap<String, Int>? = xs
            var repeat = run
            if (cur != null) {
                while (repeat) {
                    cur = null
                    repeat = false
                }
            }
            return cur == null
        }"#;
    assert_refines_map_route(source);

    // Keep construction in the entry, not in f, so it cannot mask a
    // regression in the standalone routing assertion above.
    let source = format!(
        "{source}\n{}",
        r#"fun main(): Unit {
            if (f(mutableMapOf<String, Int>(), true)) { println("cleared") }
            else { println("stale non-null state") }
            if (!f(mutableMapOf<String, Int>(), false)) { println("preserved") }
            else { println("unexpected null") }
            if (f(null, true)) { println("absent") }
            else { println("unexpected map") }
        }"#
    );
    let run = crate::native_tests::emit_link_and_run("nullable_map_loop.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"cleared\npreserved\nabsent\n");
}

#[test]
fn reassigned_nullable_map_loop_reads_size_after_fresh_null_check() {
    let source = r#"fun f(own xs: MutableMap<String, Int>?): Int {
            var cur: MutableMap<String, Int>? = xs
            if (cur != null) {
                var i = 0
                while (i < 1) {
                    cur = mutableMapOf<String, Int>()
                    i = i + 1
                }
            }
            return if (cur != null) cur.size else 0
        }"#;
    assert_refines_map_route(source);
}

fn assert_refines_map_route(source: &str) {
    let (res, routed) = route(source);
    let program = res.unwrap_or_else(|e| panic!("{source}: {e:?}"));
    assert!(routed, "expected refine routing for:\n{source}");
    crate::ssa::verify::verify_program(&program)
        .unwrap_or_else(|e| panic!("SSA verify failed for {source}: {e:?}"));
    crate::llvm::render_verified_program(&program)
        .unwrap_or_else(|e| panic!("verified LLVM failed for {source}: {e:?}"));
}

#[test]
fn default_map_operations_route_to_refine() {
    for source in [
        "fun f(): Int { val m = mapOf<String, Int>(); return m.size }",
        "fun f(): Boolean { val m = mutableMapOf<Int, Int>(); return m.contains(1) }",
        "fun f(): Int { var m = mutableMapOf<Int, Int>(); m[1] = 42; return m.size }",
    ] {
        let (res, routed) = route(source);
        assert!(routed, "expected refine routing for:\n{source}");
        let program = res.unwrap_or_else(|e| panic!("{source}: {e:?}"));
        crate::ssa::verify::verify_program(&program)
            .unwrap_or_else(|e| panic!("SSA verify failed for {source}: {e:?}"));
        let llvm = crate::llvm::render_verified_program(&program)
            .unwrap_or_else(|e| panic!("verified LLVM failed for {source}: {e:?}"));
        assert!(!llvm.is_empty());
    }
}

#[test]
fn default_rc_construction_and_container_size_route_to_refine() {
    for source in [
        "fun f(): Int { val r = Rc(7); return r.value }",
        "fun f(xs: List<Int>): Int = xs.size",
        "fun f(): Int { val xs = arrayOf(1, 2, 3); return xs.size }",
    ] {
        let (res, routed) = route(source);
        assert!(routed, "expected refine routing for:\n{source}");
        let program = res.unwrap_or_else(|e| panic!("{source}: {e:?}"));
        crate::ssa::verify::verify_program(&program)
            .unwrap_or_else(|e| panic!("SSA verify failed for {source}: {e:?}"));
        let llvm = crate::llvm::render_verified_program(&program)
            .unwrap_or_else(|e| panic!("verified LLVM failed for {source}: {e:?}"));
        assert!(!llvm.is_empty());
    }
}

const MIXED_NULLABLE_REPLACEMENT_SOURCE: &str = r#"
class Node {}
fun observe(value: Node): Unit { println("node") }
fun observeSize(own size: Int): Unit { if (size == 0) { println("map-empty") }; if (size == 2) { println("list-two") } }
fun f(own input: Node?, own replacement: Node?): Unit {
    val map = mapOf<String, Int>()
    val list = listOf(1, 2)
    val retained = Rc(7)
    val mapSize = map.size
    val listSize = list.size
    observeSize(mapSize)
    observeSize(listSize)
    var x = input
    when (x) {
        null -> {}
        else -> {
            x = replacement
            if (((x) != null)) { observe((x)) }
        }
    }
}
fun main(): Unit { f(Node(), Node()); f(Node(), null); f(null, Node()) }
"#;

#[test]
fn mixed_nullable_replacement_refines_with_map_rc_and_size() {
    let source = MIXED_NULLABLE_REPLACEMENT_SOURCE;
    let (result, routed) = super::routing::routes_from_entry(source, "main");
    let program = result.expect("ordinary mixed source lowers");
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .expect("the mixed caller is really emitted");
    assert!(routed.contains(&function.name), "{routed:?}");
    assert_mixed_container_operations(function);
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let output = crate::native_tests::emit_link_and_run("mixed-families.ko", source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"map-empty\nlist-two\nnode\nmap-empty\nlist-two\nmap-empty\nlist-two\n",
    );
}

fn assert_mixed_container_operations(function: &crate::ssa::model::Function) {
    use crate::ssa::model::Operation;

    let ops = &function.instructions;
    for (operation, matches) in [
        (
            "MapConstruct",
            (|op| matches!(op, Operation::MapConstruct { .. })) as fn(&Operation) -> bool,
        ),
        ("MapSize", |op| matches!(op, Operation::MapSize { .. })),
        ("ContainerLength", |op| {
            matches!(op, Operation::ContainerLength { .. })
        }),
        ("SharedAllocate", |op| {
            matches!(op, Operation::SharedAllocate { .. })
        }),
    ] {
        assert_eq!(
            ops.iter().filter(|i| matches(&i.operation)).count(),
            1,
            "the mixed function emits exactly one {operation}"
        );
    }
}

#[test]
fn mixed_nullable_read_before_clear_retains_compatibility_container_operations() {
    let source = MIXED_NULLABLE_REPLACEMENT_SOURCE.replace(
        "            x = replacement\n            if (((x) != null)) { observe((x)) }",
        "            observe(x)\n            x = null",
    );
    assert_ne!(source, MIXED_NULLABLE_REPLACEMENT_SOURCE);
    let (result, routes) = super::routing::routes_from_entry(&source, "main");
    let program = result.expect("mixed read-before-clear source lowers");
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .expect("the mixed caller is emitted");
    assert!(!routes.contains(&function.name), "{routes:?}");
    assert_mixed_container_operations(function);
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let output =
        crate::native_tests::emit_link_and_run("mixed-read-before-clear.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"map-empty\nlist-two\nnode\nmap-empty\nlist-two\nnode\nmap-empty\nlist-two\n",
    );
}

#[path = "scalar/constructor_overwrite.rs"]
mod constructor_overwrite;

#[test]
fn mixed_nullable_null_literal_overwrite_refines_with_map_rc_and_size() {
    let source = MIXED_NULLABLE_REPLACEMENT_SOURCE.replace("x = replacement", "x = null");
    assert_ne!(source, MIXED_NULLABLE_REPLACEMENT_SOURCE);
    let (result, routes) = super::routing::routes_from_entry(&source, "main");
    let program = result.expect("ordinary mixed source lowers");
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .unwrap();
    assert!(routes.contains(&function.name), "{routes:?}");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let output = crate::native_tests::emit_link_and_run("mixed-null-literal.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"map-empty\nlist-two\nmap-empty\nlist-two\nmap-empty\nlist-two\n",
    );
}

#[path = "scalar/read_then_clear.rs"]
mod read_then_clear;

#[test]
fn nullable_literal_overwrite_keeps_old_owner_drop_and_actual_null_edge() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::Operation,
    };
    use lang_frontend::name_resolution::SymbolKind;
    let source = r#"
class Node {}
fun observe(value: Node): Unit { println("unexpected node") }
fun f(own input: Node?): Unit {
    var x = input
    when (x) {
        null -> { println("skip") }
        else -> {
            x = null
            if (x != null) { observe(x) }
            println("clear")
        }
    }
}
fun main(): Unit { f(Node()); f(null) }
"#;
    let (root, root_routes) = super::routing::routes_from_entry(source, "main");
    let unit = UnitSource::analyze("nullable-literal-overwrite.ko", source).unwrap();
    let (memory, memory_routes) =
        observe_routing(|| unit.lower_entry(unit.declaration("main", SymbolKind::Function)));
    let (memory, entry) = memory.unwrap();
    let root = root.unwrap();
    for (program, routes) in [(&root, root_routes), (&memory, memory_routes)] {
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|op| matches!(op.operation, Operation::NullableIsNull { .. }))
                .count(),
            1,
            "original subject is a presence test"
        );
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|op| matches!(op.operation, Operation::NullableNull { .. }))
                .count(),
            1,
            "the replacement instantiates its own null"
        );
        crate::ssa::verify::verify_program(program).unwrap();
        crate::llvm::render_verified_program(program).unwrap();
    }
    let llvm = crate::llvm::render_verified_program_with_entry(&memory, entry).unwrap();
    assert_success(
        &run_counted_allocations_in_order(&llvm, &[0]),
        b"clear\nskip\n",
    );

    // A payload read of the old subject before replacement is not a presence-only write.
    let payload_first = source.replace(
        "            x = null",
        "            observe(x)\n            x = null",
    );
    read_then_clear::check_read_then_clear_frontend_facts(&payload_first);
    let (result, routes) = super::routing::routes_from_entry(&payload_first, "main");
    let program = result.expect("payload-read neighbor still lowers");
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.contains(".f.d"))
        .unwrap();
    assert!(!routes.contains(&function.name), "{routes:?}");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
}

#[test]
fn nullable_rebinding_refines_with_or_without_container_families() {
    let input = MIXED_NULLABLE_REPLACEMENT_SOURCE;
    let start = input.find("    val map = ").unwrap();
    let replacement = input.find("    var x = input").unwrap();
    let closing = input.find("\n}\nfun main").unwrap();
    let variant = |prefix: &str, body: &str| {
        format!("{}{}{}{}", &input[..start], prefix, body, &input[closing..])
    };
    let branches = &input[replacement..closing];
    for (name, source, expected_route, expected_stdout) in [
        (
            "replacement without families",
            variant("", branches),
            true,
            b"node\n".as_slice(),
        ),
        (
            "families without nullable control",
            variant(&input[start..replacement], ""),
            true,
            b"map-empty\nlist-two\nmap-empty\nlist-two\nmap-empty\nlist-two\n".as_slice(),
        ),
    ] {
        let (result, routes) = super::routing::routes_from_entry(&source, "main");
        let program = result.unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.starts_with("koven.p.f.d"))
            .unwrap();
        assert_eq!(routes.contains(&function.name), expected_route, "{name}");
        crate::ssa::verify::verify_program(&program).unwrap();
        let output =
            crate::native_tests::emit_link_and_run("mixed-route-control.ko", &source, "main");
        crate::native_tests::boxed_enum_tests::assert_success(&output, expected_stdout);
    }
}

#[test]
fn nullable_subject_rebinding_keeps_replacement_and_fresh_guard_separate() {
    let source = r#"
class Node {}
fun observe(value: Node): Unit { println("node") }
fun f(own input: Node?, own replacement: Node?): Unit {
    var x = input
    when (x) {
        null -> {}
        else -> {
            x = replacement
            if (x != null) { observe(x) }
        }
    }
}
fun main(): Unit { f(Node(), Node()); f(Node(), null); f(null, Node()) }
"#;
    let guard = "            if (x != null) { observe(x) }";
    let inside_write =
        "    when (x) {\n        null -> {}\n        else -> {\n            x = replacement";
    let outside_write =
        "    x = replacement\n    when (x) {\n        null -> {}\n        else -> {";
    for (candidate, expected_refine) in [
        (source.replace(guard, ""), true),
        (source.to_owned(), true),
        (
            source
                .replace(inside_write, outside_write)
                .replace(guard, "            observe(x)"),
            true,
        ),
    ] {
        let (result, routes) = super::routing::routes_from_entry(&candidate, "main");
        let program = result.unwrap();
        let function = program.modules[0]
            .functions
            .iter()
            .find(|function| function.name.starts_with("koven.p.f.d"))
            .unwrap();
        assert_eq!(routes.contains(&function.name), expected_refine);
        crate::ssa::verify::verify_program(&program).unwrap();
    }
}

#[test]
fn nullable_subject_replacement_drops_old_and_new_owners_once_on_real_edges() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::Operation,
    };
    use lang_frontend::name_resolution::SymbolKind;

    let source = r#"
class Node(val label: String) {}
fun observe(value: Node): Unit { println(value.label) }
fun f(own input: Node?, own replacement: Node?): Unit {
    var x = input
    when (x) {
        null -> {}
        else -> {
            x = replacement
            if (x != null) { observe(x) }
        }
    }
}
fun main(): Unit {
    f(Node("old-present"), Node("new-present"))
    f(Node("old-null-rhs"), null)
    f(null, Node("unused-rhs"))
}
"#;
    let (rooted, routes) = super::routing::routes_from_entry(source, "main");
    let unit = UnitSource::analyze("nullable-replace-owners.ko", source).unwrap();
    let (memory, memory_routes) =
        observe_routing(|| unit.lower_entry(unit.declaration("main", SymbolKind::Function)));
    for (program, routes) in [
        (rooted.unwrap(), routes),
        (memory.unwrap().0, memory_routes),
    ] {
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::NullableIsNull { .. }))
                .count(),
            1,
            "only the original subject uses a pure presence test; the new payload needs its own proof"
        );
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
    }
    let (program, entry) = unit
        .lower_entry(unit.declaration("main", SymbolKind::Function))
        .unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations_in_order(&llvm, &[0, 1, 2, 3]);
    assert_success(&output, b"new-present\n");
}

mod owned_generic;

mod bare_loop;

mod local_compound;

mod owned_string_return;

mod string_concat_return;

mod string_borrow_binary;

#[test]
fn ordinary_borrowed_class_scalar_field_uses_the_entry_loan_without_an_anchor() {
    use crate::ssa::model::{EntityId, Operation};

    for body in ["{ val anchor: Int? = null; return tag.n }", "= tag.n"] {
        let source = format!("class Tag(val n: Int)\nfun f(tag: Tag): Int {body}");
        let (result, routed) = super::route(&source);
        let program = result.expect("ordinary Unit field read lowers");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(routed, "borrowed scalar field should refine: {source}");
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let [EntityId::Loan(input)] = function
            .block(function.entry_block().unwrap())
            .unwrap()
            .parameters
            .as_slice()
        else {
            panic!("original borrowed parameter")
        };
        let operations: Vec<_> = function
            .instructions
            .iter()
            .filter_map(|instruction| match instruction.operation {
                Operation::HeapFieldRead { receiver, field } => Some((receiver, field)),
                Operation::BorrowBegin { .. }
                | Operation::BorrowEnd { .. }
                | Operation::Drop { .. } => panic!("local lifetime action on borrowed parameter"),
                _ => None,
            })
            .collect();
        assert_eq!(operations, [(*input, 0)]);
    }
}

#[test]
fn empty_owned_packet_sink_refines_and_drops_the_entry_owner_once() {
    use crate::ssa::model::{EntityId, Operation};

    for body in ["{ val anchor: Int? = null }", "{}"] {
        let source =
            format!("class Packet(val text: String)\nfun f(own item: Packet): Unit {body}");
        let (result, routed) = super::route(&source);
        let program = result.expect("ordinary Unit empty sink lowers");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(routed, "actual owned sink should refine: {source}");
        let f = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let block = f.block(f.entry_block().unwrap()).unwrap();
        let [EntityId::Value(owner)] = block.parameters.as_slice() else {
            panic!("one original owner")
        };
        let drops: Vec<_> = f
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::Drop { .. }))
            .collect();
        let [drop] = drops.as_slice() else {
            panic!("one actual Drop")
        };
        assert_eq!(drop.operation, Operation::Drop { owner: *owner });
        assert_eq!(
            drop.block, block.id,
            "the frontend entry obligation is applied at entry"
        );
    }
}
