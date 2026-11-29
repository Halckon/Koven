//! Local destructuring and temporary sequential-source routing contracts.

use super::route;

#[test]
fn temporary_sequential_for_routes_with_local_destructuring_on_either_side() {
    let pattern = "val (second, first) = Pair(20, 22)";
    for constructor in ["arrayOf", "listOf", "mutableListOf"] {
        let iteration = format!(
            "for ((value, _) in {constructor}(Pair(20, 22))) {{ if (value == 20) {{ println(\"loop\") }} }}"
        );
        for (before, after) in [(pattern, iteration.as_str()), (&iteration, pattern)] {
            let source = format!(
                "value class Pair(val first: Int, val second: Int)\n\
                 fun f(): Int {{ {before}; {after}; return first }}"
            );
            let (result, routed) = route(&source);
            assert!(
                routed,
                "local destructuring requires refine: {source}\n{:?}",
                result.as_ref().err()
            );
            let program = result.expect("admitted body must lower");
            crate::ssa::verify::verify_program(&program).expect("program verifies");
        }
    }
}

#[test]
fn temporary_sequential_for_does_not_inherit_sibling_local_destructuring() {
    let source = r#"
    value class Pair(val first: Int, val second: Int)
    fun sibling(): Int { val (second, first) = Pair(20, 22); return first }
    fun f(): Unit { for (item in listOf("kept")) { println(item) } }
    "#;
    let (result, routed) = route(source);
    assert!(!routed, "f has no local destructuring of its own");
    crate::ssa::verify::verify_program(&result.expect("the retained route lowers"))
        .expect("program verifies");
}

#[test]
fn move_only_enum_when_routes_with_temporary_sequential_iteration() {
    for constructor in ["arrayOf", "listOf", "mutableListOf"] {
        let source = format!(
            r#"
class Marker(val label: String)
enum class Choice {{ Yes(payload: Marker), Other }}
fun f(flag: Boolean): String {{
    val subject: Choice = if (flag) {{ Choice.Yes(Marker("owned")) }} else {{ Choice.Other }}
    return when (subject) {{
        is Choice.Yes -> {{
            for (_ in {constructor}("item")) {{ println("loop") }}
            "yes"
        }}
        else -> "other"
    }}
}}
"#
        );
        let (result, routed) = route(&source);
        assert!(routed, "{constructor}: {:?}", result.as_ref().err());
        crate::ssa::verify::verify_program(&result.expect("MoveOnly enum when requires Refine"))
            .expect("temporary iteration and enum cleanup verify together");
    }
}

#[test]
fn temporary_iteration_does_not_inherit_a_sibling_move_only_enum_when() {
    let source = r#"
class Marker(val label: String)
enum class Choice { Yes(payload: Marker), Other }
fun choose(subject: Choice): String =
    when (subject) { is Choice.Yes -> "yes"; else -> "other" }
fun f(): Unit { for (item in listOf("kept")) { println(item) } }
"#;
    let (result, routed) = route(source);
    assert!(
        !routed,
        "the ordinary loop keeps its existing lowering route"
    );
    crate::ssa::verify::verify_program(&result.expect("the ordinary loop lowers"))
        .expect("the existing route verifies");
}

#[test]
fn temporary_iteration_preserves_each_when_routing_boundary() {
    let cases = [
        ("subject: Boolean", "(subject)", "true", false),
        ("subject: Boolean, test: Boolean", "(subject)", "test", true),
        ("subject: Boolean", "", "subject", true),
        ("subject: Int", "(subject)", "1", true),
        ("borrow subject: String", "(subject)", "\"yes\"", true),
    ];
    for (parameters, head, selector, expected_route) in cases {
        let source = format!(
            r#"
fun f({parameters}): String {{
    return when {head} {{
        {selector} -> {{
            for (_ in listOf("item")) {{ println("loop") }}
            "matched"
        }}
        else -> "other"
    }}
}}
"#
        );
        let (result, routed) = route(&source);
        assert_eq!(
            routed,
            expected_route,
            "{source}: {:?}",
            result.as_ref().err()
        );
        crate::ssa::verify::verify_program(&result.expect("both routes lower"))
            .expect("the resulting SSA verifies");
    }
}

#[test]
fn nullable_boolean_when_routes_with_temporary_iteration() {
    for (selector, tail) in [("true", "false -> 2; null -> 3"), ("null", "else -> 2")] {
        let source = format!(
            r#"
fun f(subject: Boolean?): Int = when (subject) {{
    {selector} -> {{ for (_ in listOf("item")) {{ println("loop") }}; 1 }}
    {tail}
}}
"#
        );
        let (result, routed) = route(&source);
        assert!(routed, "{source}: {:?}", result.as_ref().err());
        crate::ssa::verify::verify_program(&result.expect("nullable Bool when requires Refine"))
            .expect("nullable selectors and iteration verify");
    }
}

#[test]
fn function_value_when_routes_with_temporary_iteration() {
    let source = r#"
fun f(flag: Boolean): Unit {
    val callback: (Int) -> Int = when {
        flag -> {
            for (_ in listOf("item")) { println("loop") }
            ({ n -> n })
        }
        else -> ({ n -> n })
    }
}
"#;
    let (result, routed) = route(source);
    assert!(routed, "{:?}", result.as_ref().err());
    crate::ssa::verify::verify_program(&result.expect("the callable join requires Refine"))
        .expect("the callable join and temporary loop verify together");
}

#[test]
fn temporary_iteration_and_while_require_a_reached_when_in_the_same_callable() {
    let prefix = r#"while (false) {}; for (_ in listOf("item")) { println("loop") }"#;
    let when = r#"when { true -> println("when") }"#;
    for (body, expected_route) in [
        (format!("{prefix}; {when}"), true),
        (format!("{when}; {prefix}"), true),
        (format!("{prefix}; return; {when}"), false),
        (
            format!(
                "val unrelated = {{ when {{ true -> println(\"nested\"); else -> println(\"other\") }} }}; {prefix}"
            ),
            false,
        ),
    ] {
        let source = format!("fun f(): Unit {{ {body} }}");
        let (result, routed) = route(&source);
        assert_eq!(
            routed,
            expected_route,
            "{source}: {:?}",
            result.as_ref().err()
        );
        crate::ssa::verify::verify_program(&result.expect("the selected route lowers"))
            .expect("the selected route verifies");
    }
}

#[test]
fn while_and_temporary_for_route_after_local_destructuring() {
    let pattern = "val (second, first) = Pair(20, 22)";
    for constructor in ["arrayOf", "listOf", "mutableListOf"] {
        let iteration = format!(
            "while (false) {{}}; for ((value, _) in {constructor}(Pair(20, 22))) {{ if (value == 20) {{ println(\"loop\") }} }}"
        );
        for (before, after) in [(pattern, iteration.as_str()), (&iteration, pattern)] {
            let source = format!(
                "value class Pair(val first: Int, val second: Int)\n\
                 fun f(): Int {{ {before}; {after}; return first }}"
            );
            let (result, routed) = route(&source);
            assert!(routed, "{source}\n{:?}", result.as_ref().err());
            crate::ssa::verify::verify_program(&result.expect("combined provider lowers"))
                .expect("verified program");
        }
    }
}

#[test]
fn while_local_destructuring_refine_invalidates_reassigned_nullable_view() {
    let source = r#"
    value class Pair(val first: Int, val second: Int)
    fun f(flag: Boolean): Unit {
        val (second, first) = Pair(20, 22)
        var outer: String? = "first"
        if (outer != null) {
            while (flag && first == 20) {
                outer = "second"
                break
            }
        }
        for ((value, _) in listOf(Pair(20, 22))) {
            if (value == first) { println("loop") }
        }
        if (outer != null && outer == "second") { println("changed") }
    }
    "#;
    let (result, routed) = route(source);
    assert!(routed, "{:?}", result.as_ref().err());
    crate::ssa::verify::verify_program(&result.expect("nullable loop lowers"))
        .expect("verified program");
}

#[test]
fn while_and_temporary_for_keep_legacy_when_destructuring_is_not_reached() {
    let cases = [
        "fun f(): Unit { while (false) {}; for (item in listOf(\"kept\")) { println(item) } }",
        "fun sibling(): Int { val (second, first) = Pair(20, 22); return first }\n\
         fun f(): Unit { while (false) {}; for (item in listOf(\"kept\")) { println(item) } }",
        "fun f(): Unit { while (false) {}; for (item in listOf(\"kept\")) { println(item) }; return; val (second, first) = Pair(20, 22) }",
        "fun f(): Unit { val nested = { val (second, first) = Pair(20, 22); first }; while (false) {}; for (item in listOf(\"kept\")) { println(item) } }",
    ];
    for code in cases {
        let source = format!("value class Pair(val first: Int, val second: Int)\n{code}");
        let (result, routed) = route(&source);
        assert!(!routed, "{code}");
        crate::ssa::verify::verify_program(&result.expect("legacy route still lowers"))
            .expect("verified program");
    }
}

#[test]
fn constant_while_edges_cannot_lend_destructuring_route() {
    let pattern = "val (second, first) = Pair(20, 22)";
    for code in [
        format!(
            "while (false) {{ {pattern} }}; for (item in listOf(\"kept\")) {{ println(item) }}"
        ),
        format!("for (item in listOf(\"kept\")) {{ println(item) }}; while (true) {{}}; {pattern}"),
    ] {
        let source = format!(
            "value class Pair(val first: Int, val second: Int)\nfun f(): Unit {{ {code} }}"
        );
        let (result, routed) = route(&source);
        assert!(!routed, "{code}");
        let program = result.unwrap_or_else(|error| panic!("{code}: {error:?}"));
        crate::ssa::verify::verify_program(&program).expect("reachable loop edges verify");
    }
}

const TERMINATING_CONSTRUCTOR_PREFIX: &str = r#"
        class Plain(val first: Int, val second: Int)
        fun firstArgument(): Int { println("first argument"); return 1 }
        fun f(flag: Boolean): Unit {
            val result = Plain(firstArgument(), if (flag) {
                while (true) { return }
                1
            } else {
                while (true) { return }
                2
            })
        }
    "#;

#[path = "temporary_sequential_for/mixed_constructor_loop.rs"]
mod mixed_constructor_loop;

#[test]
fn terminating_constructor_prefix_lowers_on_the_retained_route() {
    let source = TERMINATING_CONSTRUCTOR_PREFIX;
    let (result, routed) = route(source);
    assert!(
        !routed,
        "the scalar-field construction stays on retained Unit"
    );
    crate::ssa::verify::verify_program(&result.expect("the abandoned constructor lowers"))
        .expect("both return edges and the evaluated prefix verify");
}

#[test]
fn observe_terminating_constructor_prefix_frontend_boundary() {
    use lang_frontend::{
        name_resolution::SourceUnitInput,
        parser::{Expression, Statement},
        source::SourceMap,
        type_checking::{UnitExpressionId, UnitStatementId, standard_environments},
    };

    let source = TERMINATING_CONSTRUCTOR_PREFIX;
    let continuing = source.replace("while (true) { return }\n                2", "2");
    assert_ne!(continuing, source);
    for (text, terminating) in [(source, true), (&continuing, false)] {
        let mut sources = SourceMap::new();
        let source_text = format!("package p\n{text}");
        let (id, file) =
            crate::ssa::unit_lower_test_support::parsed(&mut sources, "p/main.ko", &source_text);
        let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
        let (env, types) = standard_environments();
        let (names, typed, owned) =
            crate::ssa::unit_lower_test_support::analyze(&sources, &inputs, &env, &types);
        let [unit] = names.names().index().source_units() else {
            panic!("single source");
        };
        let (expr, call) = file
            .ast()
            .expressions()
            .iter()
            .find(|(_, expr)| {
                matches!(expr.payload(), Expression::Call { .. })
                    && sources
                        .slice(expr.span())
                        .unwrap()
                        .starts_with("Plain(firstArgument(),")
            })
            .expect("exact original constructor expression");
        let Expression::Call { arguments, .. } = call.payload() else {
            unreachable!()
        };
        let [first, conditional] = arguments.as_slice() else {
            panic!("two exact arguments");
        };
        let [call, first, conditional] = [expr, first.value, conditional.value]
            .map(|expr| UnitExpressionId::new(unit.id(), expr));
        let facts = typed.types();
        let loops: Vec<_> = file
            .ast()
            .statements()
            .iter()
            .filter(|(_, node)| matches!(node.payload(), Statement::While { .. }))
            .map(|(id, node)| {
                (
                    node.span(),
                    facts.loop_falls_through(UnitStatementId::new(unit.id(), id)),
                )
            })
            .collect();
        let returns: Vec<_> = file
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| matches!(node.payload(), Expression::Return { .. }))
            .map(|(id, node)| {
                (
                    node.span(),
                    facts.expression_falls_through(UnitExpressionId::new(unit.id(), id)),
                )
            })
            .collect();
        assert_eq!(facts.expression_falls_through(first), Some(true));
        assert_eq!(loops.len(), if terminating { 2 } else { 1 });
        assert!(returns.iter().all(|(_, flow)| *flow == Some(false)));
        let plans = owned
            .ownership()
            .construction_plans()
            .iter()
            .filter(|plan| plan.construction() == call)
            .collect::<Vec<_>>();
        // The existing ordinary producer describes both syntactic operands and a root;
        // it does not issue the runtime-only termination proof for the literal loop.
        assert_eq!(facts.expression_falls_through(conditional), Some(true));
        assert!(loops.iter().all(|(_, flow)| *flow == Some(true)));
        assert!(facts.construction(call).is_some() && facts.call(call).is_none());
        let [plan] = plans.as_slice() else {
            panic!("one existing construction plan");
        };
        assert!(plan.terminating_operand().is_none());
        assert!(plan.root_obligation().is_some());
        assert_eq!(plan.deliveries().len(), 2);

        // This deliberately records the current conservative parent completion. The
        // desired never-allocates claim is a separate RED, not a new admission rule.
        assert_eq!(facts.expression_falls_through(call), Some(true));
    }
}

#[test]
fn terminating_constructor_prefix_retains_both_native_exits() {
    use crate::ssa::model::{Operation, TerminatorKind};

    let source = TERMINATING_CONSTRUCTOR_PREFIX;
    let continuing = source.replace("while (true) { return }\n                2", "2");
    assert_ne!(continuing, source);
    for (text, terminating) in [(source, true), (&continuing, false)] {
        let (lowered, refined) = route(text);
        let program = lowered.expect("retained lowering still accepts both valid programs");
        crate::ssa::verify::verify_program(&program).unwrap();
        let [module] = program.modules.as_slice() else {
            panic!("one source module");
        };
        let function = module
            .functions
            .iter()
            .find(|f| f.name.starts_with("koven.p.f.d"))
            .unwrap();
        let prefix = module
            .functions
            .iter()
            .find(|f| f.name.starts_with("koven.p.firstArgument.d"))
            .unwrap();
        assert_eq!(function.instructions.iter().filter(|op| matches!(op.operation, Operation::DirectCall { callee, .. } if callee == prefix.id)).count(), 1);
        if terminating {
            assert!(
                !refined,
                "preserve the verified original Compatibility boundary"
            );
            assert!(!function.instructions.iter().any(|op| matches!(
                op.operation,
                Operation::HeapAllocate { .. }
                    | Operation::HeapFieldRead { .. }
                    | Operation::Drop { .. }
            )));
            assert_eq!(function.blocks.iter().filter_map(|b| b.terminator.as_ref()).filter(|t| matches!(&t.kind, TerminatorKind::Return { values } if values.is_empty())).count(), 2);
        } else {
            // A continuing alternative must not acquire a never-allocates certificate.
            assert!(
                function
                    .instructions
                    .iter()
                    .any(|op| matches!(op.operation, Operation::HeapAllocate { .. }))
            );
        }
        crate::llvm::render_verified_program(&program).unwrap();
    }
    let executable = crate::native_tests::emit_link_and_run(
        "terminated-constructor-compatibility.ko",
        &format!("{source}\nfun main(): Unit {{ f(true); f(false) }}"),
        "main",
    );
    assert!(executable.status.success(), "{executable:?}");
    assert_eq!(executable.stdout, b"first argument\nfirst argument\n");
}

#[test]
fn bare_loop_without_break_cannot_lend_destructuring_route() {
    let source = r#"
    value class Pair(val first: Int, val second: Int)
    fun f(own pair: Pair): Unit {
        while (false) {}
        for (item in listOf("kept")) { println(item) }
        loop {}
        val (second, first) = pair
    }
    "#;
    let (result, routed) = route(source);
    assert!(
        !routed,
        "the local destructuring is after a loop without an exit"
    );
    crate::ssa::verify::verify_program(&result.expect("legacy route still lowers"))
        .expect("verified program");
}

#[test]
fn named_sequential_for_shares_the_qualified_while_route() {
    let source = r#"
    value class Pair(val first: Int, val second: Int)
    fun f(): Int {
        val (second, first) = Pair(20, 22)
        val xs = listOf(Pair(20, 22))
        while (false) {}
        for ((value, _) in xs) { if (value == first) { println("loop") } }
        return first
    }
    "#;
    let (result, routed) = route(source);
    assert!(routed, "{:?}", result.as_ref().err());
    crate::ssa::verify::verify_program(&result.expect("named provider lowers"))
        .expect("verified program");
}

#[test]
fn qualified_sequential_for_invalidates_reassigned_nullable_view() {
    let source = r#"
    value class Pair(val first: Int, val second: Int)
    fun f(): Unit {
        val (second, first) = Pair(20, 22)
        var outer: String? = "first"
        if (outer != null) {
            while (false) {}
            for (item in listOf("kept")) { outer = "second" }
        }
        if (outer != null && outer == "second") { println("changed") }
    }
    "#;
    let (result, routed) = route(source);
    assert!(routed, "{:?}", result.as_ref().err());
    crate::ssa::verify::verify_program(&result.expect("sequential loop lowers"))
        .expect("verified program");
}

#[test]
fn local_destructuring_qualifies_while_root_reassignment_without_a_for() {
    let source = r#"
    value class Pair(val first: Int, val second: Int)
    fun f(flag: Boolean): Unit {
        val (second, first) = Pair(20, 22)
        var outer: String? = "first"
        if (outer != null) {
            while (flag && first == 20) {
                outer = "second"
                break
            }
        }
        if (outer != null && outer == "second") { println("changed") }
    }
    "#;
    let (result, routed) = route(source);
    assert!(routed, "{:?}", result.as_ref().err());
    crate::ssa::verify::verify_program(&result.expect("standalone while lowers"))
        .expect("verified program");
}

#[test]
fn numeric_for_routes_refine_without_using_local_destructuring_to_retire_outer_proof() {
    let source = r#"
    value class Pair(val first: Int, val second: Int)
    fun f(own range: IntRange): Unit {
        val (second, first) = Pair(20, 22)
        var outer: String? = "first"
        if (outer != null) {
            while (false) {}
            for (item in range) { outer = "second" }
        }
        if (outer != null && outer == "second") { println("changed") }
    }
    "#;
    let (result, routed) = route(source);
    assert!(
        routed,
        "numeric for has no legacy proof policy after SPEC-0388"
    );
    crate::ssa::verify::verify_program(&result.expect("numeric for lowers in refine"))
        .expect("verified program");
}

#[test]
fn nested_while_does_not_veto_enclosing_named_iteration() {
    for body in [
        "println(\"nested\")",
        "while (false) {}; println(\"nested\")",
    ] {
        let source = format!(
            r#"fun f(): Unit {{
                val nested: () -> Unit = {{ {body} }}
                nested()
                val xs = listOf("kept")
                for (item in xs) {{ println(item) }}
            }}"#
        );
        let (result, routed) = route(&source);
        assert!(
            routed,
            "outer route changed with nested body {body}: {:?}",
            result.as_ref().err()
        );
        crate::ssa::verify::verify_program(&result.expect("named iteration lowers"))
            .expect("the callable and iteration both verify");
    }
}

#[test]
fn while_in_the_same_callable_keeps_its_named_iteration_gate() {
    let source = r#"
        fun f(): Unit {
            while (false) {}
            val xs = listOf("kept")
            for (item in xs) { println(item) }
        }
    "#;
    let (result, routed) = route(source);
    assert!(
        !routed,
        "a while in f retains the existing route restriction"
    );
    crate::ssa::verify::verify_program(&result.expect("ordinary Unit lowers"))
        .expect("verified program");
}

pub(in crate::ssa) mod control_completion {
    //! Ordinary completion must agree with emitted CFG exits.
    use super::super::{render_program, route};

    #[test]
    fn named_nothing_call_uses_refine_and_stops_at_the_call() {
        for callee in [
            r#"fun stop(): Nothing = error("stop")"#,
            "fun stop(): Nothing = stop()",
            "fun stop(): Nothing { loop { continue } }",
        ] {
            let (result, routed) = route(&format!("{callee}\nfun f(): Int = stop()"));
            assert!(routed, "a direct Nothing result must qualify for refine");
            let program = result.unwrap();
            let rendered = render_program(&program);
            assert!(rendered.contains("noreturn"));
            assert!(rendered.contains("unreachable"));
        }
    }

    #[test]
    fn exhaustive_when_inside_loop_keeps_the_suffix_unreachable() {
        for (declarations, subject, arms) in [
            ("", "Boolean", "(true) -> continue; false -> continue"),
            (
                "",
                "Boolean",
                "true -> continue; false -> continue; else -> break",
            ),
            (
                "enum class Flag { A, B }",
                "Flag",
                "Flag.A -> continue; Flag.B -> continue; else -> break",
            ),
        ] {
            let source = format!(
                "{declarations}\nfun f(flag: {subject}): Int {{ loop {{ when (flag) {{ {arms} }}; break }} }}"
            );
            let (result, routed) = route(&source);
            let program = result.unwrap_or_else(|error| panic!("{arms}: {error:?}"));
            assert!(routed, "{arms}");
            crate::llvm::render_verified_program(&program).expect("loop lowers to verified LLVM");
        }
    }

    #[test]
    fn while_condition_without_a_false_edge_keeps_the_suffix_unreachable() {
        let (program, routed) = route(
            "fun unreachable(): Unit {}
         fun f(flag: Boolean): Int {
             loop {
                 when { flag -> {}; else -> {} }
                 while (flag || ((return 7) == 0)) {}
                 unreachable()
                 break
             }
             unreachable()
         }",
        );
        assert!(
            routed,
            "refine must skip the dead calls in both loop suffixes"
        );
        crate::llvm::render_verified_program(&program.unwrap()).expect("verified while control");
    }
}

#[path = "temporary_sequential_for/structural_constructor_sibling.rs"]
mod structural_constructor_sibling;

#[test]
fn standalone_scalar_array_iteration_no_longer_requires_an_unrelated_anchor() {
    const LOOP: &str = r#"for (item in arrayOf(1, 2)) {
        if (item == 2) { println("two") }
    }"#;
    let plain = format!("fun f(): Unit {{ {LOOP} }}");
    let anchored = format!(
        "value class Pair(val first: Int, val second: Int)\n\
         fun f(): Unit {{ val (first, second) = Pair(3, 4); {LOOP} }}"
    );
    use crate::ssa::model::{EntityId, EntityType, Operation};
    for source in [&anchored, &plain] {
        let (result, routed) = route(source);
        let program = result.expect("ordinary Unit lowers");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(
            routed,
            "unmodified original function should refine: {source}"
        );
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let constructors: Vec<_> = function
            .instructions
            .iter()
            .filter_map(|instruction| match instruction.operation {
                Operation::ContainerConstruct { container, .. } => Some(container),
                _ => None,
            })
            .collect();
        let [container] = constructors.as_slice() else {
            panic!("one actual array construction")
        };
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|instruction| matches!(
                    instruction.operation,
                    Operation::Drop { owner } if function.entity(EntityId::Value(owner))
                        .is_some_and(|entity| entity.ty == EntityType::Value(*container))
                ))
                .count(),
            1,
            "the temporary array owner has one drop, independent of the String print operand",
        );
    }
    let output = crate::native_tests::emit_link_and_run("standalone-array-for.ko", &plain, "f");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"two\n");
}

#[test]
fn standalone_scalar_array_call_iteration_refines_once_without_anchor() {
    use crate::ssa::model::{EntityId, EntityType, Operation};

    let prelude = r#"
fun make(): Array<Int> { println("make"); return arrayOf(1, 2) }
value class Pair(val first: Int, val second: Int)
"#;
    const LOOP: &str = r#"for (item in make()) {
        if (item == 2) { println("two") }
    }"#;
    let plain = format!("{prelude}\nfun f(): Unit {{ {LOOP} }}");
    let anchored =
        format!("{prelude}\nfun f(): Unit {{ val (first, second) = Pair(3, 4); {LOOP} }}");
    for source in [&anchored, &plain] {
        let (result, routed) = route(source);
        let program = result.expect("ordinary Unit lowers");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(
            routed,
            "original loop should refine without unrelated anchor: {source}"
        );
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let make = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".make.d"))
            .unwrap();
        let calls: Vec<_> = function
            .instructions
            .iter()
            .filter(|instruction| {
                matches!(
                    instruction.operation, Operation::DirectCall { callee, .. } if callee == make.id
                )
            })
            .collect();
        let [call] = calls.as_slice() else {
            panic!("one provider call")
        };
        let [owner @ EntityId::Value(_)] = call.results.as_slice() else {
            panic!("real owned container")
        };
        let EntityType::Value(ty) = function.entity(*owner).unwrap().ty else {
            panic!("value")
        };
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|instruction| matches!(
                    instruction.operation,
                    Operation::Drop { owner } if function.entity(EntityId::Value(owner))
                        .is_some_and(|entity| entity.ty == EntityType::Value(ty))
                ))
                .count(),
            1
        );
    }
    let output =
        crate::native_tests::emit_link_and_run("standalone-array-for-call.ko", &plain, "f");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"make\ntwo\n");
}

const SCALAR_ARRAY_FACTORY_SOURCE: &str = r#"
fun make(seed: Int): Array<Int> { println("make"); return arrayOf(1, 2) }
fun f(): Unit {
    for (item in make(0)) { if (item == 2) { println("two") } }
}
fun pick(seed: Int, keep: Boolean): Array<Int> {
    if (keep) { return arrayOf(seed) }
    return arrayOf(0)
}
fun g(): Unit {
    for (n in pick(7, true)) { if (n == 7) { println("selected") } }
}
fun main(): Unit { f(); g() }
"#;

fn assert_scalar_array_factory_loans(source: &str) {
    use super::routing::from_same_producer;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::{instructions, result},
        model::{EntityId, LoanKind, Operation, ScalarConstant},
    };

    let (lowered, routes) = super::routing::routes_from_entry(source, "main");
    let program = lowered.expect("ordinary provider lowering");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = &program.modules[0];
    let named = |name| {
        module
            .functions
            .iter()
            .find(|f| f.name.contains(&format!(".{name}.d")))
            .unwrap()
    };
    for (caller, callee, expected) in [
        ("f", "make", &[ScalarConstant::Integer(0)][..]),
        (
            "g",
            "pick",
            &[ScalarConstant::Integer(7), ScalarConstant::Boolean(true)][..],
        ),
    ] {
        let function = named(caller);
        assert!(routes.contains(&function.name), "{routes:?}");
        let calls = function.instructions.iter().filter(|i| matches!(&i.operation,
            Operation::DirectCall { callee: target, receiver: None, .. } if *target == named(callee).id)).collect::<Vec<_>>();
        let [call] = calls.as_slice() else {
            panic!("one actual factory call")
        };
        let Operation::DirectCall { arguments, .. } = &call.operation else {
            unreachable!()
        };
        let [EntityId::Value(owner)] = call.results.as_slice() else {
            panic!("actual owned Array result")
        };
        assert_eq!(arguments.len(), expected.len());

        let block = function
            .blocks
            .iter()
            .find(|block| block.instructions.contains(&call.id))
            .expect("factory call block");
        let ops = instructions(function, block.id).expect("real factory preheader");
        let ordinal = |matches: &dyn Fn(&Operation) -> bool| {
            let sites = ops
                .iter()
                .enumerate()
                .filter_map(|(index, i)| matches(&i.operation).then_some(index))
                .collect::<Vec<_>>();
            let [only] = sites.as_slice() else {
                panic!("one matching operation in the factory block: {sites:?}")
            };
            *only
        };
        let at = ops.iter().position(|i| i.id == call.id).unwrap();
        let provider =
            ordinal(&|op| matches!(op, Operation::RootPlace { owner: actual } if actual == owner));
        let [EntityId::Place(provider_place)] = ops[provider].results.as_slice() else {
            panic!("provider place")
        };
        let borrow_at = ordinal(&|op| {
            matches!(op, Operation::BorrowBegin { place, kind: LoanKind::Shared }
            if place == provider_place)
        });
        let [source @ EntityId::Loan(_)] = ops[borrow_at].results.as_slice() else {
            panic!("provider source loan")
        };

        let mut previous_begin = None;
        for (&actual, expected) in arguments.iter().zip(expected) {
            let EntityId::Loan(loan) = actual else {
                panic!("real loan, not copied ownership")
            };
            let begin = result(function, actual).expect("argument loan");
            let Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } = begin.operation
            else {
                panic!("shared scalar loan")
            };
            let place = result(function, EntityId::Place(place)).unwrap();
            let Operation::RootPlace { owner: temporary } = place.operation else {
                panic!("scalar temporary place")
            };
            let constant = result(function, EntityId::Value(temporary)).unwrap();
            assert!(matches!(&constant.operation, Operation::Constant(value) if value == expected));
            let constant_at = ops
                .iter()
                .position(|i| i.id == constant.id)
                .expect("constant in the actual factory block");
            let begin_at = ops
                .iter()
                .position(|i| i.id == begin.id)
                .expect("loan in the actual factory block");
            let end_at = ordinal(
                &|op| matches!(op, Operation::BorrowEnd { loan: actual } if *actual == loan),
            );
            assert!(previous_begin.is_none_or(|previous| previous < constant_at));
            assert!(
                constant_at < begin_at
                    && begin_at < at
                    && at < end_at
                    && end_at < provider
                    && provider < borrow_at
            );
            previous_begin = Some(begin_at);
        }
        let mut releases = 0;
        let mut source_ends = 0;
        for block in &function.blocks {
            let ops = instructions(function, block.id).expect("verified block");
            let mut ended_source = false;
            for i in ops {
                match i.operation {
                    Operation::BorrowEnd { loan }
                        if from_same_producer(function, EntityId::Loan(loan), *source) =>
                    {
                        source_ends += 1;
                        ended_source = true;
                    }
                    Operation::Drop { owner: actual }
                        if from_same_producer(
                            function,
                            EntityId::Value(actual),
                            EntityId::Value(*owner),
                        ) =>
                    {
                        releases += 1;
                        assert!(
                            ended_source,
                            "finish the exact provider borrow before dropping its owner"
                        );
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(
            (source_ends, releases),
            (1, 1),
            "one real source end and original owner Drop"
        );
    }
}

#[test]
fn standalone_array_factory_ends_real_scalar_loans_before_using_the_provider() {
    assert_scalar_array_factory_loans(SCALAR_ARRAY_FACTORY_SOURCE);
    let run = crate::native_tests::emit_link_and_run(
        "standalone-array-borrowed-scalars.ko",
        SCALAR_ARRAY_FACTORY_SOURCE,
        "main",
    );
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"make\ntwo\nselected\n");
}

#[test]
fn grouped_scalar_array_factory_ends_the_same_real_loans_before_the_provider() {
    let grouped = SCALAR_ARRAY_FACTORY_SOURCE
        .replace("in make(0)", "in make((0))")
        .replace("in pick(7, true)", "in pick((7), ((true)))");
    assert!(grouped.contains("in make((0))") && grouped.contains("in pick((7), ((true)))"));
    assert_scalar_array_factory_loans(&grouped);

    // Matching type and value are not an argument-end proof for a calculation.
    let computed = grouped.replace("in make((0))", "in make((0 + 0))");
    assert_ne!(computed, grouped);
    let (result, routed) = route(&computed);
    assert!(
        !routed,
        "the computed operand has no scalar short-end witness"
    );
    crate::ssa::verify::verify_program(&result.expect("valid Compatibility control")).unwrap();
}

#[test]
fn literal_array_break_and_exhaustion_end_the_same_original_provider_on_distinct_edges() {
    use super::routing::routes_from_entry;
    use crate::ssa::model::{EntityId, Operation};

    // Keep the original Compatibility control's conditional Break and add an
    // independent control condition; the provider cleanup, not syntax, admits both.
    const SOURCE: &str = r#"fun f(): Unit {
    for (item in arrayOf(1, 2)) {
        if (item == 2) { break }
    }
}
fun observe(stop: Boolean): Unit {
    for (item in arrayOf(1, 2)) {
        println("visit")
        if (stop) { break }
    }
}
fun main(): Unit { f(); observe(true); println("between"); observe(false) }"#;
    let (lowered, routes) = routes_from_entry(SOURCE, "main");
    let program = lowered.expect("ordinary provider SSA");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();

    for name in ["f", "observe"] {
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.starts_with(&format!("koven.p.{name}.d")))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        let owner = function
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::ContainerConstruct { .. }, [EntityId::Value(owner)]) => Some(*owner),
                _ => None,
            })
            .expect("the real literal array owner");
        assert_sequential_provider_break_and_exhaustion(function, owner);
    }

    let unrelated_edge = SOURCE.replace(
        "if (item == 2) { break }",
        "if (item == 1) { continue }; if (item == 2) { return }",
    );
    assert_ne!(unrelated_edge, SOURCE);
    let (lowered, routed) = route(&unrelated_edge);
    assert!(
        !routed,
        "mixed Continue/Return is outside either exit proof"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal mixed exits on the old route"))
        .unwrap();

    let output = crate::native_tests::emit_link_and_run("literal-array-break.ko", SOURCE, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"visit\nbetween\nvisit\nvisit\n",
    );
}

fn assert_sequential_provider_break_and_exhaustion(
    function: &crate::ssa::model::Function,
    owner: crate::ssa::model::ValueId,
) {
    use super::routing::from_same_producer;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, LoanKind, Operation, TerminatorKind},
    };
    let place = function
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::RootPlace { owner: root }, [EntityId::Place(place)]) if *root == owner => {
                Some(*place)
            }
            _ => None,
        })
        .expect("source root place");
    let shared = |place| {
        function
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (
                    Operation::BorrowBegin {
                        place: origin,
                        kind: LoanKind::Shared,
                    },
                    [loan @ EntityId::Loan(_)],
                ) if *origin == place => Some(*loan),
                _ => None,
            })
            .expect("real shared borrow")
    };
    let source_loan = shared(place);
    let elem_place = function
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::ContainerElementPlace { owner, .. }, [EntityId::Place(place)])
                if from_same_producer(function, *owner, source_loan) =>
            {
                Some(*place)
            }
            _ => None,
        })
        .expect("element from the original source");
    let element_loan = shared(elem_place);

    let closes = function
        .blocks
        .iter()
        .filter_map(|block| {
            let ops = instructions(function, block.id).unwrap();
            let owner_drop = ops.iter().position(|inst| {
                matches!(inst.operation, Operation::Drop { owner: dropped }
            if from_same_producer(function, EntityId::Value(dropped), EntityId::Value(owner)))
            })?;
            let loan_end = |expected| {
                ops.iter().position(|inst| {
                    matches!(inst.operation, Operation::BorrowEnd { loan }
            if from_same_producer(function, EntityId::Loan(loan), expected))
                })
            };
            let source_end = loan_end(source_loan).expect("original source end on this edge");
            assert!(source_end < owner_drop);
            let element_end = loan_end(element_loan);
            assert!(element_end.is_none_or(|element_end| element_end < source_end));
            let TerminatorKind::Branch(edge) = &block.terminator.as_ref().unwrap().kind else {
                panic!("each cleanup path then joins the loop exit")
            };
            Some((block.id, edge.target, element_end.is_some()))
        })
        .collect::<Vec<_>>();
    let [first, second] = closes.as_slice() else {
        panic!("one cleanup per Break and exhaustion edge: {closes:?}")
    };
    assert_ne!(first.0, second.0);
    assert_eq!(first.1, second.1, "both actual paths join after cleanup");
    assert_ne!(
        first.2, second.2,
        "only Break carries the active element to end"
    );
}

#[test]
fn factory_array_break_and_exhaustion_join_after_retiring_the_actual_returned_owner() {
    use super::routing::routes_from_entry;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, Operation},
    };

    const SOURCE: &str = r#"fun make(): Array<Int> { println("make"); return arrayOf(1, 2) }
value class Pair(val first: Int, val second: Int)
fun f(): Unit {
    for (item in make()) {
        if (item == 2) { break }
    }
}
fun produce(seed: Int): Array<Int> { println("produce"); return arrayOf(seed, seed) }
fun observe(stop: Boolean): Unit {
    for (item in produce(7)) {
        if (item == 7) { println("visit") }
        if (stop) { break }
    }
}
fun main(): Unit { f(); observe(true); println("between"); observe(false) }"#;
    let (lowered, routes) = routes_from_entry(SOURCE, "main");
    let program = lowered.expect("real ordinary Unit");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = &program.modules[0];
    let named = |name| {
        module
            .functions
            .iter()
            .find(|f| f.name.starts_with(&format!("koven.p.{name}.d")))
            .unwrap()
    };
    for (caller, callee) in [("f", "make"), ("observe", "produce")] {
        let function = named(caller);
        assert!(routes.contains(&function.name), "{routes:?}");
        let calls = function
            .instructions
            .iter()
            .filter(|i| {
                matches!(&i.operation,
            Operation::DirectCall { callee: target, receiver: None, .. }
                if *target == named(callee).id)
            })
            .collect::<Vec<_>>();
        let [call] = calls.as_slice() else {
            panic!("exactly one provider dispatch per invocation")
        };
        let [EntityId::Value(owner)] = call.results.as_slice() else {
            panic!("real returned owner")
        };
        if caller == "observe" {
            let Operation::DirectCall { arguments, .. } = &call.operation else {
                unreachable!()
            };
            let [EntityId::Loan(arg)] = arguments.as_slice() else {
                panic!("one original Borrow scalar")
            };
            let preheader = function
                .blocks
                .iter()
                .find(|b| b.instructions.contains(&call.id))
                .unwrap();
            let ops = instructions(function, preheader.id).unwrap();
            let dispatch = ops.iter().position(|i| i.id == call.id).unwrap();
            let ends = ops
                .iter()
                .enumerate()
                .filter_map(|(i, op)| {
                    (op.operation == Operation::BorrowEnd { loan: *arg }).then_some(i)
                })
                .collect::<Vec<_>>();
            let [end] = ends.as_slice() else {
                panic!("unique real argument end before iteration")
            };
            let provider = ops
                .iter()
                .position(|op| op.operation == Operation::RootPlace { owner: *owner })
                .unwrap();
            assert!(dispatch < *end && *end < provider);
        }
        assert_sequential_provider_break_and_exhaustion(function, *owner);
    }

    let other_exit = SOURCE.replace("if (item == 2) { break }", "if (item == 2) { return }");
    assert_ne!(other_exit, SOURCE);
    let (lowered, refined) = route(&other_exit);
    assert!(!refined, "Return still needs a caller-exit cleanup proof");
    crate::ssa::verify::verify_program(&lowered.expect("legal Compatibility control")).unwrap();

    let native = crate::native_tests::emit_link_and_run("factory-array-break.ko", SOURCE, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &native,
        b"make\nproduce\nvisit\nbetween\nproduce\nvisit\nvisit\n",
    );
}

#[test]
fn factory_array_continue_reuses_the_actual_provider_and_advances_its_cursor() {
    use super::routing::routes_from_entry;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, Operation},
    };

    const SOURCE: &str = r#"fun make(seed: Int): Array<Int> { println("make"); return arrayOf(seed, 8) }
fun f(): Unit {
    for (item in make(7)) {
        if (item == 7) { continue }
        println("visit")
    }
}
fun main(): Unit { f() }"#;

    let (program, routes) = routes_from_entry(SOURCE, "main");
    let program = program.expect("ordinary Unit lowers the original Continue edge");
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .expect("actual f");
    assert!(routes.contains(&function.name), "{routes:?}");
    crate::ssa::verify::verify_program(&program).unwrap();

    let [call] = function
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::DirectCall { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("the factory is evaluated once");
    };
    let [EntityId::Value(provider_owner)] = call.results.as_slice() else {
        panic!("the original factory result");
    };
    let Operation::DirectCall { arguments, .. } = &call.operation else {
        unreachable!()
    };
    let [EntityId::Loan(factory_argument)] = arguments.as_slice() else {
        panic!("the original scalar Borrow argument");
    };
    let preheader = instructions(function, call.block).unwrap();
    let starts_at = preheader.iter().position(|i| i.id == call.id).unwrap();
    let argument_ends = preheader
        .iter()
        .enumerate()
        .filter_map(|(index, i)| {
            (i.operation
                == (Operation::BorrowEnd {
                    loan: *factory_argument,
                }))
            .then_some(index)
        })
        .collect::<Vec<_>>();
    let [arg_end] = argument_ends.as_slice() else {
        panic!("one actual short loan end");
    };
    let (root_at, root) = preheader
        .iter()
        .enumerate()
        .find_map(|(index, i)| match (&i.operation, i.results.as_slice()) {
            (Operation::RootPlace { owner }, [EntityId::Place(place)])
                if owner == provider_owner =>
            {
                Some((index, *place))
            }
            _ => None,
        })
        .expect("iteration root is the direct factory result");
    assert!(starts_at < *arg_end && *arg_end < root_at);
    assert_sequential_provider_continue_and_exhaustion(
        function,
        *provider_owner,
        root,
        &preheader,
        SOURCE,
    );

    let unsupported = SOURCE.replace("{ continue }", "{ return }");
    let (program, refined) = route(&unsupported);
    assert!(!refined, "Return still needs a distinct caller-exit proof");
    crate::ssa::verify::verify_program(&program.expect("valid Return on Compatibility")).unwrap();

    let output =
        crate::native_tests::emit_link_and_run("factory-array-continue.ko", SOURCE, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"make\nvisit\n");
}

fn assert_sequential_provider_continue_and_exhaustion(
    function: &crate::ssa::model::Function,
    owner: crate::ssa::model::ValueId,
    root: crate::ssa::model::PlaceId,
    preheader: &[&crate::ssa::model::Instruction],
    source_text: &str,
) {
    use super::routing::from_same_producer;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::{instructions, parameter},
        model::{
            BinaryOperator, ComparisonOperator, EntityId, LoanKind, Operation, ScalarConstant,
            TerminatorKind,
        },
    };

    let shared_of = |place| {
        function
            .instructions
            .iter()
            .find_map(|i| match (&i.operation, i.results.as_slice()) {
                (
                    Operation::BorrowBegin {
                        place: origin,
                        kind: LoanKind::Shared,
                    },
                    [loan @ EntityId::Loan(_)],
                ) if *origin == place => Some(*loan),
                _ => None,
            })
            .expect("actual shared loan")
    };
    let source = shared_of(root);
    let (element, cursor) = function
        .instructions
        .iter()
        .find_map(|i| match (&i.operation, i.results.as_slice()) {
            (Operation::ContainerElementPlace { owner, index }, [EntityId::Place(place)])
                if from_same_producer(function, *owner, source) =>
            {
                Some((*place, *index))
            }
            _ => None,
        })
        .expect("element and cursor of the same provider");
    let element = shared_of(element);
    let header = function.blocks.iter().find(|b|
        matches!(b.terminator.as_ref().map(|t| &t.kind), Some(TerminatorKind::Conditional { when_true, .. })
            if function.block(when_true.target).is_some_and(|body|
                body.instructions.iter().any(|id| matches!(function.instruction(*id).unwrap().operation,
                    Operation::ContainerElementPlace { index, .. } if index == cursor))))
    ).expect("the actual provider header");
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &header.terminator.as_ref().unwrap().kind
    else {
        unreachable!()
    };
    let header_test = instructions(function, header.id)
        .unwrap()
        .into_iter()
        .find(|inst| inst.results == [EntityId::Value(*condition)])
        .expect("actual provider header condition");
    let Operation::Compare {
        operator: ComparisonOperator::LessThan,
        left: header_cursor,
        ..
    } = header_test.operation
    else {
        panic!("the real provider bound comparison")
    };
    let (_, cursor_slot) = parameter(function, EntityId::Value(header_cursor)).unwrap();
    let (element_block, element_cursor_slot) =
        parameter(function, EntityId::Value(cursor)).unwrap();
    assert_eq!(element_block, when_true.target);
    assert_eq!(
        when_true.arguments[element_cursor_slot],
        EntityId::Value(header_cursor)
    );

    let qualified_start = "package p\n".len() + source_text.find("continue").unwrap();
    let back = function.blocks.iter().find(|block|
        block.terminator.as_ref().is_some_and(|term| term.origin.span().start() == qualified_start
            && matches!(&term.kind, TerminatorKind::Branch(edge) if edge.target == header.id))
    ).expect("the actual qualified Continue branches to the same header");
    let TerminatorKind::Branch(edge) = &back.terminator.as_ref().unwrap().kind else {
        unreachable!()
    };
    let on_back = instructions(function, back.id).unwrap();
    let closes = on_back
        .iter()
        .enumerate()
        .filter_map(|(position, i)| match i.operation {
            Operation::BorrowEnd { loan }
                if from_same_producer(function, EntityId::Loan(loan), element) =>
            {
                Some(position)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [closes] = closes.as_slice() else {
        panic!("Continue ends its own current element exactly once")
    };
    let advances = on_back
        .iter()
        .enumerate()
        .filter_map(|(position, i)| match (&i.operation, i.results.as_slice()) {
            (
                Operation::Binary {
                    operator: BinaryOperator::Add,
                    right,
                    ..
                },
                [next @ EntityId::Value(_)],
            ) if edge.arguments[cursor_slot] == *next
                && preheader.iter().any(|candidate| {
                    matches!(
                        candidate.operation,
                        Operation::Constant(ScalarConstant::Integer(1))
                    ) && matches!(candidate.results.as_slice(), [one]
                        if from_same_producer(function, EntityId::Value(*right), *one))
                }) =>
            {
                Some(position)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [advance] = advances.as_slice() else {
        panic!("Continue advances a real carried cursor")
    };
    assert!(closes < advance);
    assert!(
        edge.arguments
            .iter()
            .copied()
            .any(|actual| from_same_producer(function, actual, source))
    );
    assert!(
        edge.arguments
            .iter()
            .copied()
            .any(|actual| from_same_producer(function, actual, EntityId::Value(owner)))
    );

    let root_drops = function
        .instructions
        .iter()
        .filter_map(|i| match i.operation {
            Operation::Drop { owner: dropped }
                if from_same_producer(
                    function,
                    EntityId::Value(dropped),
                    EntityId::Value(owner),
                ) =>
            {
                Some(i)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [drop] = root_drops.as_slice() else {
        panic!("only exhaustion drops the original provider");
    };
    // Literal and factory layouts may split the straight exhaustion path
    // differently. Follow the false edge to the unique provider cleanup.
    let mut exhaustion = Vec::new();
    let mut current = when_false.target;
    let mut visited = std::collections::HashSet::new();
    loop {
        assert!(visited.insert(current), "exhaustion cannot revisit a block");
        assert_ne!(current, header.id, "exhaustion cannot re-enter the loop");
        exhaustion.extend(instructions(function, current).unwrap());
        if current == drop.block {
            break;
        }
        let block = function.block(current).unwrap();
        let TerminatorKind::Branch(next) = &block.terminator.as_ref().unwrap().kind else {
            panic!("exhaustion must reach the unique provider drop on a straight path");
        };
        current = next.target;
    }
    let drop_at = exhaustion.iter().position(|i| i.id == drop.id).unwrap();
    let ends = exhaustion
        .iter()
        .enumerate()
        .filter_map(|(index, i)| match i.operation {
            Operation::BorrowEnd { loan }
                if from_same_producer(function, EntityId::Loan(loan), source) =>
            {
                Some(index)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [end] = ends.as_slice() else {
        panic!("unique exhaustion end of the same provider");
    };
    assert!(*end < drop_at);
}

#[test]
fn literal_integer_array_continue_closes_only_the_current_element() {
    use super::routing::routes_from_entry;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, Operation},
    };
    const SOURCE: &str = r#"fun f(): Unit {
    for (item in arrayOf(1, 2)) {
        if (item == 1) { continue }
        if (item == 2) { println("second") }
    }
}
fun main(): Unit { f() }"#;
    let (program, routes) = routes_from_entry(SOURCE, "main");
    let program = program.expect("ordinary literal Int Array Continue");
    crate::ssa::verify::verify_program(&program).unwrap();
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .unwrap();
    assert!(routes.contains(&function.name), "{routes:?}");
    let [construct] = function
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::ContainerConstruct { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual one literal construction")
    };
    let [EntityId::Value(owner)] = construct.results.as_slice() else {
        panic!("the literal provider owner")
    };
    let preheader = instructions(function, construct.block).unwrap();
    let root = preheader
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::RootPlace { owner: actual }, [EntityId::Place(root)])
                if actual == owner =>
            {
                Some(*root)
            }
            _ => None,
        })
        .expect("exact literal owner root");
    assert_sequential_provider_continue_and_exhaustion(function, *owner, root, &preheader, SOURCE);

    let output =
        crate::native_tests::emit_link_and_run("literal-int-array-continue.ko", SOURCE, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"second\n");
}

#[test]
fn literal_integer_array_mixed_jumps_publish_exact_cleanup_on_refine() {
    use crate::ssa::{
        refine::observe_routing,
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, declaration, parsed},
        verify::verify_program,
    };
    use lang_frontend::{
        name_resolution::SourceUnitInput,
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind as Exit, UnitIterationSourceAccess, UnitLoanTarget,
        },
        parser::{Expression, Statement},
        source::SourceMap,
        type_checking::{
            IterationProvider, SequentialContainerKind, UnitExpressionId,
            UnitSequentialIterationBinding, UnitStatementId, standard_environments,
        },
    };

    // Exact mixed-exit control from the adjacent single-Continue test.
    let text = r#"package p
fun f(): Unit {
    for (item in arrayOf(1, 2)) {
        if (item == 1) { continue }
        if (item == 2) { break }
    }
}
fun main(): Unit { f() }"#;
    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, "p/main.ko", text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &file)];
    let (environment, types) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
    let ast = file.ast();
    let [source_unit] = names.names().index().source_units() else {
        panic!("one actual source unit");
    };
    assert_eq!(source_unit.source_id(), source);
    let source_unit = source_unit.id();
    let mut loops = ast
        .statements()
        .iter()
        .filter_map(|(id, node)| match node.payload() {
            Statement::For { body, .. } => Some((id, *body)),
            _ => None,
        });
    let (statement, body) = loops.next().expect("one actual for statement");
    assert!(loops.next().is_none());
    let loop_id = UnitStatementId::new(source_unit, statement);
    let body_end = UnitDropPoint::AfterStatement(UnitStatementId::new(source_unit, body));
    let [plan] = owned.ownership().iterations() else {
        panic!("one actual complete iteration plan");
    };
    let descriptor = plan.descriptor();
    assert_eq!(
        descriptor.provider(),
        IterationProvider::Sequential(SequentialContainerKind::Array)
    );
    let provider = descriptor.source();
    assert_eq!(provider.source_unit(), source_unit);
    assert_eq!(
        sources.slice(ast.expressions().get(provider.expression()).unwrap().span()),
        Ok("arrayOf(1, 2)")
    );
    assert_eq!(plan.source_access(), UnitIterationSourceAccess::Temporary);
    assert_eq!(plan.source(), Some(&UnitLoanTarget::Temporary(provider)));
    let UnitSequentialIterationBinding::Name(binding) = descriptor.binding() else {
        panic!("exact element binding");
    };
    assert_eq!(binding.source_unit(), source_unit);

    let mut seen = [false; 4];
    for exit in plan.exits() {
        let (row, actions, closes_provider) = match exit.kind() {
            Exit::Fallthrough => {
                assert_eq!(exit.point(), body_end);
                (
                    0,
                    enter_element_end(exit.actions(), loop_id, *binding),
                    false,
                )
            }
            Exit::Exhaustion => {
                assert_eq!(exit.point(), UnitDropPoint::LoopExit(loop_id));
                (1, exit.actions(), true)
            }
            Exit::Break(jump) | Exit::Continue(jump) => {
                let breaking = matches!(exit.kind(), Exit::Break(_));
                let label = if breaking { "break" } else { "continue" };
                let actual: Vec<_> = ast
                    .expressions()
                    .iter()
                    .filter_map(|(id, node)| {
                        (sources.slice(node.span()) == Ok(label)
                            && matches!(
                                (breaking, node.payload()),
                                (true, Expression::Break { .. })
                                    | (false, Expression::Continue { .. })
                            ))
                        .then_some(UnitExpressionId::new(source_unit, id))
                    })
                    .collect();
                assert_eq!(actual, [jump], "actual qualified {label} identity");
                assert_eq!(exit.point(), UnitDropPoint::ControlTransfer(jump));
                (
                    if breaking { 2 } else { 3 },
                    enter_element_end(exit.actions(), loop_id, *binding),
                    breaking,
                )
            }
            extra => panic!("unexpected exit receipt: {extra:?}"),
        };
        assert!(
            !std::mem::replace(&mut seen[row], true),
            "duplicate receipt: {:?}",
            exit.kind()
        );
        if closes_provider {
            let [
                Action::FinishProvider(finished),
                Action::EndSource(ended),
                Action::Drop(drop),
            ] = actions
            else {
                panic!("ordered provider/source/drop receipt: {actions:?}");
            };
            assert_eq!((*finished, *ended), (loop_id, loop_id));
            assert_eq!(drop.point(), exit.point());
            assert_eq!(drop.target(), UnitDropTarget::Temporary(provider));
            assert!(!drop.is_conditional_temporary());
        } else {
            assert!(
                actions.is_empty(),
                "no provider closure on an element-only exit: {actions:?}"
            );
        }
    }
    assert_eq!(seen, [true; 4], "each real exit needs one complete receipt");

    let (lowered, routed) = observe_routing(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &owned,
            declaration(&names, "p", "f"),
        )
    });
    assert!(
        routed.iter().any(|name| name.starts_with("koven.p.f.d")),
        "the verified mixed control must route through Refine: {routed:?}"
    );
    let (program, entry) = lowered.expect("ordinary Refine mixed literal Array body");
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();

    #[cfg(target_os = "macos")]
    {
        // Include a reachable post-jump item and one normal fallthrough.
        // The second run keeps both syntax edges but bypasses Break at runtime.
        for (values, expected) in [
            ("1, 2, 3, 4", b"second\ndone\n".as_slice()),
            ("1, 2, 4", b"second\nother\ndone\n".as_slice()),
        ] {
            let source = format!(
                "fun f(): Unit {{ for (item in arrayOf({values})) {{\nif (item == 1) {{ continue }}\nif (item == 3) {{ break }}\nif (item == 2) {{ println(\"second\") }} else {{ println(\"other\") }}\n}} }}\nfun main(): Unit {{ f(); println(\"done\") }}"
            );
            let (result, refined) = route(&source);
            assert!(refined, "native control stays on ordinary Refine: {values}");
            verify_program(&result.expect("native control lowers")).unwrap();
            let output = crate::native_tests::emit_link_and_run(
                "literal-int-array-mixed-jumps.ko",
                &source,
                "main",
            );
            crate::native_tests::boxed_enum_tests::assert_success(&output, expected);
        }
    }
}

fn enter_element_end(
    actions: &[lang_frontend::ownership_checking::UnitIterationCleanupAction],
    loop_id: lang_frontend::type_checking::UnitStatementId,
    binding: lang_frontend::name_resolution::UnitSymbolId,
) -> &[lang_frontend::ownership_checking::UnitIterationCleanupAction] {
    use lang_frontend::ownership_checking::UnitIterationCleanupAction as Action;
    let [
        Action::EndBinding { statement, symbol },
        Action::EndElement(provider),
        rest @ ..,
    ] = actions
    else {
        panic!("exact element binding must end before its element: {actions:?}");
    };
    assert_eq!(
        (*statement, *symbol, *provider),
        (loop_id, binding, loop_id)
    );
    rest
}

#[test]
fn literal_integer_array_unit_return_retires_the_actual_provider() {
    use super::routing::from_same_producer;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, LoanKind, Operation, TerminatorKind},
        refine::observe_routing,
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, declaration, parsed},
        verify::verify_program,
    };
    use lang_frontend::{
        name_resolution::SourceUnitInput,
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind as Exit, UnitIterationSourceAccess, UnitLoanTarget,
        },
        parser::Expression,
        source::SourceMap,
        type_checking::{UnitExpressionId, UnitSequentialIterationBinding, standard_environments},
    };

    const SOURCE: &str = r#"fun f(): Unit {
    for (item in arrayOf(1, 2)) {
        if (item == 1) { return }
        println("item")
    }
}
fun main(): Unit { f(); println("done") }"#;
    let mut sources = SourceMap::new();
    let text = format!("package p\n{SOURCE}");
    let (source, file) = parsed(&mut sources, "p/main.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &file)];
    let (environment, types) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
    let [plan] = owned.ownership().iterations() else {
        panic!("one actual temporary Array iteration");
    };
    let descriptor = plan.descriptor();
    let loop_id = descriptor.statement();
    let provider = descriptor.source();
    assert_eq!(plan.source_access(), UnitIterationSourceAccess::Temporary);
    assert_eq!(plan.source(), Some(&UnitLoanTarget::Temporary(provider)));
    let UnitSequentialIterationBinding::Name(binding) = descriptor.binding() else {
        panic!("actual scalar element binding");
    };
    let (jump, jump_span) = file
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| {
            matches!(node.payload(), Expression::Return { value: None, .. }).then_some((
                UnitExpressionId::new(provider.source_unit(), id),
                node.span(),
            ))
        })
        .expect("the actual bare return");
    let point = UnitDropPoint::ControlTransfer(jump);
    let [early] = plan
        .exits()
        .iter()
        .filter(|row| row.kind() == Exit::Return(jump))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact early return receipt");
    };
    assert_eq!(early.point(), point);
    let [
        Action::FinishProvider(finished),
        Action::EndSource(ended),
        Action::Drop(drop),
    ] = enter_element_end(early.actions(), loop_id, *binding)
    else {
        panic!("ordered early provider retirement");
    };
    assert_eq!((*finished, *ended), (loop_id, loop_id));
    assert_eq!(
        (drop.point(), drop.target()),
        (point, UnitDropTarget::Temporary(provider))
    );
    assert!(!drop.is_conditional_temporary());

    let (lowered, routed) = observe_routing(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &owned,
            declaration(&names, "p", "f"),
        )
    });
    assert!(
        routed.iter().any(|name| name.starts_with("koven.p.f.d")),
        "{routed:?}"
    );
    let (program, entry) = lowered.expect("ordinary Refine handles the exact Unit return");
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let owner = function
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::ContainerConstruct { .. }, [owner @ EntityId::Value(_)]) => Some(*owner),
            _ => None,
        })
        .expect("real Array temporary");
    let root = function
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::RootPlace { owner: at }, [EntityId::Place(root)])
                if EntityId::Value(*at) == owner =>
            {
                Some(*root)
            }
            _ => None,
        })
        .expect("real provider place");
    let shared_of = |place| {
        function
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (
                    Operation::BorrowBegin {
                        place: at,
                        kind: LoanKind::Shared,
                    },
                    [loan @ EntityId::Loan(_)],
                ) if *at == place => Some(*loan),
                _ => None,
            })
            .expect("real enclosing shared loan")
    };
    let source_loan = shared_of(root);
    let element = function
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::ContainerElementPlace { owner, .. }, [EntityId::Place(place)])
                if from_same_producer(function, *owner, source_loan) =>
            {
                Some(*place)
            }
            _ => None,
        })
        .expect("element child of that same provider");
    let element_loan = shared_of(element);
    let early = function
        .blocks
        .iter()
        .find(|block| {
            block.terminator.as_ref().is_some_and(|term| {
                term.origin.span() == jump_span
                    && matches!(&term.kind, TerminatorKind::Return { values } if values.is_empty())
            })
        })
        .expect("actual source return, not a break or exhaustion");
    let sequence = instructions(function, early.id)
        .unwrap()
        .into_iter()
        .filter_map(|i| match i.operation {
            Operation::BorrowEnd { loan }
                if from_same_producer(function, EntityId::Loan(loan), element_loan) =>
            {
                Some("element")
            }
            Operation::BorrowEnd { loan }
                if from_same_producer(function, EntityId::Loan(loan), source_loan) =>
            {
                Some("source")
            }
            Operation::Drop { owner: dropped }
                if from_same_producer(function, EntityId::Value(dropped), owner) =>
            {
                Some("array")
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(sequence, ["element", "source", "array"]);
    assert_eq!(function.instructions.iter().filter(|i| matches!(i.operation,
        Operation::Drop { owner: dropped } if from_same_producer(function, EntityId::Value(dropped), owner)
    )).count(), 2, "exactly one drop per early return or exhaustion");

    #[cfg(target_os = "macos")]
    for (code, expected) in [
        (SOURCE.to_string(), b"done\n".as_slice()),
        (
            SOURCE.replace("arrayOf(1, 2)", "arrayOf(2, 3)"),
            b"item\nitem\ndone\n".as_slice(),
        ),
    ] {
        let output =
            crate::native_tests::emit_link_and_run("literal-int-array-return.ko", &code, "main");
        crate::native_tests::boxed_enum_tests::assert_success(&output, expected);
    }
}
