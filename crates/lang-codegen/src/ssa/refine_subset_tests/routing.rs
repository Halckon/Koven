//! Shared normal-Unit routing observation; no lowering mode override.
use super::*;
use crate::ssa::model::{EntityId, Origin, TerminatorKind};

fn lower(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    entry_name: &str,
) -> (Result<Program, LoweringError>, Vec<String>) {
    let (name_environment, mut type_environment) = standard_environments();
    for input in inputs {
        let _ = type_environment.authorize_range_source(sources, input.source_id());
        let _ = type_environment.authorize_range_extension_source(sources, input.source_id());
    }
    let (names, typed, owned) = analyze(sources, inputs, &name_environment, &type_environment);
    let entry = declaration(&names, "p", entry_name);
    let (result, routed) = observe_routing(|| {
        lower_scalar_unit_with_entry(
            sources,
            inputs,
            &names,
            &type_environment,
            &typed,
            &owned,
            entry,
        )
    });
    (result.map(|(program, _)| program), routed)
}

pub(super) fn routes_from_entry(
    source: &str,
    entry_name: &str,
) -> (Result<Program, LoweringError>, Vec<String>) {
    let mut sources = SourceMap::new();
    let text = format!("package p\n{source}");
    let (id, file) = parsed(&mut sources, "p/main.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
    lower(&sources, &inputs, entry_name)
}

pub(super) fn routes_with_sibling(
    source: &str,
    sibling: &str,
    reverse: bool,
) -> (Result<Program, LoweringError>, Vec<String>) {
    let mut sources = SourceMap::new();
    let (id, file) = parsed(&mut sources, "p/main.ko", &format!("package p\n{source}"));
    let (other_id, other) = parsed(
        &mut sources,
        "q/unused.ko",
        &format!("package q\n{sibling}"),
    );
    let mut inputs = [
        SourceUnitInput::new("root", "p/main.ko", id, &file),
        SourceUnitInput::new("root", "q/unused.ko", other_id, &other),
    ];
    if reverse {
        inputs.reverse();
    }
    lower(&sources, &inputs, "entry")
}

pub(super) fn route(source: &str) -> (Result<Program, LoweringError>, bool) {
    let (result, routed) = routes_from_entry(source, "f");
    let refined = routed.iter().any(|name| name.starts_with("koven.p.f.d"));
    (result, refined)
}

#[test]
fn cross_file_literal_array_routes_normal_and_break_with_resource_writeback() {
    let provider = r#"
class Guard(val label: String) { deinit() { println(label) } }
class Holder(var item: Guard)
fun change(inout slot: Guard): Unit { slot = Guard("drop:new") }
fun loop_messages(): Unit {
    for (s in arrayOf("loop:a", "loop:b")) { println(s) }
}
"#;
    let caller = r#"
import q.Guard
import q.Holder
import q.change
import q.loop_messages
fun entry(): Unit {
    val h = Holder(Guard("drop:old"))
    loop_messages()
    change(&h.item)
    println("after")
}
"#;

    let lower = |provider, reverse| {
        let (result, mut routes) = routes_with_sibling(caller, provider, reverse);
        let program = result.expect("cross-file resource writeback must lower");
        crate::ssa::verify::verify_program(&program).expect("ownership and SSA verification");
        let module = &program.modules[0];
        let find = |prefix: &str| {
            module
                .functions
                .iter()
                .find(|function| function.name.starts_with(prefix))
                .unwrap_or_else(|| panic!("missing reachable function {prefix}"))
        };
        let entry = find("koven.p.entry.d");
        let change = find("koven.q.change.d");
        let loop_messages = find("koven.q.loop_messages.d");

        for callee in [change, loop_messages] {
            assert_eq!(
                entry
                    .instructions
                    .iter()
                    .filter(|instruction| matches!(
                        instruction.operation,
                        Operation::DirectCall { callee: id, .. } if id == callee.id
                    ))
                    .count(),
                1,
                "entry must reach {} through its planned call",
                callee.name
            );
        }
        assert!(routes.contains(&entry.name), "{routes:?}");
        assert!(routes.contains(&change.name), "{routes:?}");
        assert!(routes.contains(&loop_messages.name), "{routes:?}");
        routes.sort();
        (render_program(&program), routes)
    };
    assert_eq!(lower(provider, false), lower(provider, true));
    // A terminal Break uses its own checked provider exit rather than exhaustion.
    let break_provider = provider.replace("{ println(s) }", "{ println(s); break }");
    assert_ne!(break_provider, provider);
    assert_eq!(lower(&break_provider, false), lower(&break_provider, true));
}

#[test]
fn nullable_float_equality_guards_payload_reads_with_and_without_break() {
    for (source, refined) in [
        ("fun f(a: Double?, b: Double): Boolean = a == b", Some(true)),
        (
            r#"fun f(a: Double?, b: Double): Unit {
    for (s in arrayOf("loop")) {
        if (b == a) { println(s) }
    }
}"#,
            None,
        ),
        (
            r#"fun f(a: Double?, b: Double): Unit {
    for (s in arrayOf("loop")) {
        if (b == a) { println(s) }
        break
    }
}"#,
            Some(true),
        ),
    ] {
        let (program, routed) = route(source);
        if let Some(refined) = refined {
            assert_eq!(routed, refined, "{source}");
        }
        let llvm = crate::llvm::render_verified_program(&program.expect("comparison lowers"))
            .expect("comparison LLVM verifies");
        let (before, present) = llvm
            .split_once("\nnullable.compare.present:")
            .expect("the tag test has a dedicated present edge");
        let (present, _) = present
            .split_once("\nnullable.compare.join:")
            .expect("both comparison outcomes join");
        assert!(before.contains("label %nullable.compare.join, label %nullable.compare.present"));
        assert!(!before.contains("nullable.payload = extractvalue"));
        assert!(
            present.contains("nullable.payload = extractvalue")
                && present.contains("fcmp oeq double")
        );
    }
}

#[test]
fn nullable_integer_equality_reads_payloads_only_when_both_are_present() {
    let (program, _) = route("fun f(a: Int?, b: Int): Boolean = a == b");
    let llvm = crate::llvm::render_verified_program(&program.expect("comparison lowers"))
        .expect("comparison LLVM verifies");
    let (before, present) = llvm
        .split_once("\nnullable.compare.present:")
        .expect("the tag test has a dedicated present edge");
    let (present, _) = present
        .split_once("\nnullable.compare.join:")
        .expect("both comparison outcomes join");
    assert!(before.contains("label %nullable.compare.join, label %nullable.compare.present"));
    assert!(!before.contains("nullable.payload = extractvalue"));
    assert_eq!(present.matches("extractvalue").count(), 2);
    assert!(present.contains("icmp eq i32"));
}

#[test]
fn nullable_boolean_char_equality_uses_the_declared_inline_payloads_in_both_routes() {
    use crate::ssa::{model::SsaTypeKind, verify_operation::value_type};

    for (name, payload, width) in [
        ("Boolean", SsaTypeKind::Boolean, 1),
        ("Char", SsaTypeKind::Char, 32),
    ] {
        let refined_source = format!("fun f(a: {name}?, b: {name}): Boolean = a == b");
        let fallback_source = format!(
            r#"fun missing(): Nothing? = null
fun f(a: {name}?, b: {name}): Unit {{
    if (b != a) {{ println("different") }}
    for (label in arrayOf("loop")) {{ println(label); missing()!! }}
}}"#
        );
        for (source, expected_route) in [(refined_source, true), (fallback_source, false)] {
            let (program, refined) = route(&source);
            assert_eq!(refined, expected_route, "{source}");
            let program = program.expect("nullable Boolean and Char comparisons lower");
            let module = &program.modules[0];
            let mut comparison_payloads = Vec::new();
            for function in &module.functions {
                for instruction in &function.instructions {
                    if let Operation::Compare { left, right, .. } = instruction.operation
                        && let Some(layout) = value_type(function, left)
                        && let Some((inner, niche)) = module.inline_nullable(layout)
                    {
                        assert_eq!(value_type(function, right), Some(layout));
                        assert!(!niche);
                        comparison_payloads.push(module.type_kind(inner).unwrap());
                    }
                }
            }
            assert_eq!(comparison_payloads, [&payload]);

            let llvm = crate::llvm::render_verified_program(&program)
                .expect("nullable Boolean and Char comparisons verify through LLVM");
            let (before, present) = llvm
                .split_once("\nnullable.compare.present:")
                .expect("a dedicated present edge follows the two tags");
            let (present, _) = present
                .split_once("\nnullable.compare.join:")
                .expect("both comparison outcomes join");
            assert!(
                before.contains("label %nullable.compare.join, label %nullable.compare.present")
            );
            assert!(!before.contains("nullable.payload = extractvalue"));
            assert_eq!(present.matches("extractvalue").count(), 2);
            assert!(present.contains(&format!("icmp eq i{width}")));
        }
    }
}

#[test]
fn array_for_joins_plain_and_nullable_floats() {
    for (ty, literal) in [("Float", "1.0f"), ("Double", "1.0")] {
        let source = format!(
            r#"fun f(flag: Boolean, plain: {ty}, wrapped: {ty}?): Unit {{
    for (label in arrayOf("loop")) {{
        val picked: {ty}? = if (flag) plain else wrapped
        if (picked == plain) {{ println(label) }} else {{ println("null") }}
    }}
}}
fun main(): Unit {{
    f(true, {literal}, null)
    f(false, {literal}, null)
    f(false, {literal}, {literal})
}}"#
        );
        let (program, _) = route(&source);
        let program = program.expect("both continuing branches reach an inline nullable join");
        crate::ssa::verify::verify_program(&program).expect("nullable float join SSA verifies");

        // Both the nullable join and the earlier loop guard are still used.
        // The independently sealed String provider now admits the terminal
        // Break; use two labels so the break arm cannot accidentally keep looping.
        let break_source = source
            .replace(r#"{ println("null") }"#, "{ println(\"null\") }; break")
            .replace(r#"arrayOf("loop")"#, r#"arrayOf("loop", "tail")"#);
        assert_ne!(break_source, source);
        let (breaking, refined) = route(&break_source);
        assert!(refined, "{ty} with sealed terminal Break should Refine");
        crate::ssa::verify::verify_program(&breaking.expect("valid nullable join with Break"))
            .unwrap();
        let break_run = crate::native_tests::emit_link_and_run(
            "nullable-float-join-break.ko",
            &break_source,
            "main",
        );
        crate::native_tests::boxed_enum_tests::assert_success(&break_run, b"loop\nnull\nloop\n");
        let run = crate::native_tests::emit_link_and_run("nullable-float-join.ko", &source, "main");
        crate::native_tests::boxed_enum_tests::assert_success(&run, b"loop\nnull\nloop\n");
    }
}

#[test]
fn null_only_assertion_aborts_without_creating_a_payload_proof_in_either_route() {
    for (body, refined) in [
        ("missing()!!", true),
        (
            "for (label in arrayOf(\"loop\")) { println(label); missing()!! }",
            false,
        ),
    ] {
        let source = format!("fun missing(): Nothing? = null\nfun f(): Unit {{ {body} }}",);
        let (result, routed) = route(&source);
        assert_eq!(routed, refined, "{source}");
        let program = result.expect("ordinary SSA lowers the null-only assertion");
        crate::ssa::verify::verify_program(&program).expect("complete SSA verification");
        let function = program.modules[0]
            .functions
            .iter()
            .find(|function| function.name.starts_with("koven.p.f.d"))
            .expect("entry");
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|instruction| {
                    matches!(instruction.operation, Operation::DirectCall { .. })
                })
                .count(),
            1,
            "evaluate the original operand exactly once",
        );
        assert!(!function.instructions.iter().any(|instruction| {
            matches!(instruction.operation, Operation::NullableTake { .. })
        }));
        let aborts = function
            .blocks
            .iter()
            .filter_map(|block| {
                let terminator = block.terminator.as_ref().unwrap();
                assert!(!matches!(
                    terminator.kind,
                    TerminatorKind::NullableBranch { .. }
                ));
                terminator.abort.as_ref()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            aborts,
            [&crate::ssa::model::AbortReason::Text(
                "null assertion failed".to_owned()
            )],
        );
    }
}

#[test]
fn mixed_nullable_text_comparison_reads_presence_in_both_routes() {
    for (body, refined) in [
        ("return text() == missing()", true),
        (
            r#"for (label in arrayOf("loop")) { return missing() != text() }; return false"#,
            false,
        ),
    ] {
        let source = format!(
            "fun missing(): Nothing? = null\nfun text(): String? = \"\"\nfun f(): Boolean {{ {body} }}"
        );
        let (result, routed) = route(&source);
        assert_eq!(routed, refined, "{source}");
        let program = result.expect("both routes lower the comparison");
        crate::ssa::verify::verify_program(&program).expect("complete SSA verification");
        let function = program.modules[0]
            .functions
            .iter()
            .find(|function| function.name.starts_with("koven.p.f.d"))
            .expect("entry");
        let operations = function
            .instructions
            .iter()
            .map(|instruction| &instruction.operation)
            .collect::<Vec<_>>();
        let presence = operations
            .iter()
            .position(|operation| matches!(operation, Operation::NullableIsNull { .. }))
            .expect("read the nullable string tag");
        assert_eq!(
            operations[..presence]
                .iter()
                .filter(|operation| matches!(operation, Operation::DirectCall { .. }))
                .count(),
            2,
            "both original operands complete before the comparison",
        );
        assert!(!operations.iter().any(|operation| matches!(
            operation,
            Operation::StringEqual { .. } | Operation::NullableTake { .. }
        )));
    }
}

#[test]
fn array_for_nullable_text_projection_retires_children_before_dropping_the_root() {
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::result,
        model::{EntityId, LoanKind},
    };

    let source = r#"class Inner(val text: String?)
class Middle(val inner: Inner)
class Outer(val middle: Middle)
fun make(): Outer = Outer(Middle(Inner(null)))
fun missing(): Nothing? = null
fun f(): Unit {
    for (label in arrayOf("same")) {
        if (make().middle.inner.text == missing()) { println(label) }
    }
}"#;
    let (original, refined) = route(source);
    assert!(refined, "normal loop uses its proven provider route");
    let original = original.expect("original nested class projection lowers");
    let break_source = source.replace("{ println(label) }", "{ println(label) }; break");
    assert_ne!(break_source, source);
    let (breaking, refined) = route(&break_source);
    assert!(
        refined,
        "one sealed terminal Break closes the same provider"
    );
    let breaking = breaking.expect("Refine lowers the nested class projection with Break");
    let fallback_source =
        break_source.replace("fun f(): Unit {", "fun f(): Unit { while (false) {};");
    let (fallback, refined) = route(&fallback_source);
    assert!(refined, "exact inert prefix reuses provider route");
    let fallback = fallback.expect("Refine lowers the exact inert prefix and Break");
    let effectful_prefix = fallback_source.replace("{}", r#"{ println("x") }"#);
    let (effectful, refined) = route(&effectful_prefix);
    assert!(!refined, "nonempty prefix remains outside this admission");
    let effectful = effectful.expect("existing Compatibility handles the nonempty prefix");
    for (program, expected_projections) in
        [(original, 3), (breaking, 3), (fallback, 3), (effectful, 2)]
    {
        crate::ssa::verify::verify_program(&program).expect("complete SSA verification");
        let function = program.modules[0]
            .functions
            .iter()
            .find(|function| function.name.starts_with("koven.p.f.d"))
            .unwrap();
        let instructions = &function.instructions;
        let projected = instructions
            .iter()
            .filter_map(|instruction| {
                match (&instruction.operation, instruction.results.as_slice()) {
                    (Operation::SharedHeapFieldLoan { base, .. }, [EntityId::Loan(child)]) => {
                        Some((*base, *child))
                    }
                    _ => None,
                }
            })
            .collect::<Vec<_>>();
        // Refine borrows the whole original Outer then projects each of the
        // three fields. Compatibility borrows Outer.middle's place directly.
        assert_eq!(projected.len(), expected_projections, "{projected:?}");
        assert!(projected.windows(2).all(|pair| pair[0].1 == pair[1].0));
        let root_loan = projected[0].0;
        let leaf = projected.last().unwrap().1;
        let ordinal = |predicate: &dyn Fn(&Operation) -> bool| {
            let sites = instructions
                .iter()
                .enumerate()
                .filter_map(|(ordinal, instruction)| {
                    predicate(&instruction.operation).then_some(ordinal)
                })
                .collect::<Vec<_>>();
            let [only] = sites.as_slice() else {
                panic!("one operation in the comparison, got {sites:?}")
            };
            *only
        };
        let mut previous = ordinal(
            &|op| matches!(op, Operation::NullableLoanIsNull { source } if *source == leaf),
        );
        for loan in projected
            .iter()
            .map(|(_, child)| *child)
            .rev()
            .chain([root_loan])
        {
            let end =
                ordinal(&|op| matches!(op, Operation::BorrowEnd { loan: ended } if *ended == loan));
            assert!(
                previous < end,
                "end every child before ending its direct parent"
            );
            previous = end;
        }
        let root = result(function, EntityId::Loan(root_loan)).expect("root loan");
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = root.operation
        else {
            panic!("real shared root loan")
        };
        let root_place = result(function, EntityId::Place(place)).expect("root place");
        let owner = match &root_place.operation {
            Operation::RootPlace { owner } if expected_projections == 3 => *owner,
            Operation::FieldPlace { base, .. } if expected_projections == 2 => {
                let payload =
                    result(function, EntityId::Place(*base)).expect("original heap payload");
                let Operation::HeapPayloadPlace { owner } = payload.operation else {
                    panic!("Compatibility borrows directly from the first owned field")
                };
                owner
            }
            other => panic!("unexpected origin for the root borrow: {other:?}"),
        };
        let producer = result(function, EntityId::Value(owner)).expect("original temporary");
        let Operation::DirectCall { callee, .. } = producer.operation else {
            panic!("root is the actual make() owner")
        };
        assert!(
            program.modules[0]
                .function(callee)
                .unwrap()
                .name
                .starts_with("koven.p.make.d")
        );
        let drop = ordinal(&|op| matches!(op, Operation::Drop { owner: value } if *value == owner));
        assert!(
            previous < drop,
            "drop the original make() owner after all loans"
        );
    }
}

#[test]
fn borrowed_call_result_supports_nullable_field_chain_presence() {
    let source = r#"class Inner(val text: String?) { deinit() {} }
class Outer(val inner: Inner) { deinit() {} }
fun view(borrow outer: Outer): borrow Outer from outer = outer
fun missing(): Nothing? = null
fun f(): Unit {
    val owner = Outer(Inner(null))
    borrow val alias = view(owner)
    if (alias.inner.text == missing()) { println("equal") }
}"#;
    let (result, routed) = routes_from_entry(source, "f");
    let program = result.unwrap_or_else(|err| panic!("{err:?}; routes: {routed:?}"));
    assert!(routed.iter().any(|name| name.starts_with("koven.p.f.d")));
    crate::ssa::verify::verify_program(&program).expect("complete SSA verification");
}

#[test]
fn lexical_field_reborrow_does_not_admit_unrelated_controls() {
    let source = r#"class Part(val value: Int) { deinit() {} }
class Holder(val part: Part) { deinit() {} }
fun observe(own holder: Holder, flag: Boolean): Unit {
    borrow val alias = holder.part
    borrow val child = alias
    if (flag) { println("unrelated") }
    if (child.value == 1) { println("read") }
}
fun f(): Unit { observe(Holder(Part(1)), true) }
"#;
    let (result, routed) = routes_from_entry(source, "f");
    assert!(
        matches!(
            result,
            Err(LoweringError {
                kind: crate::ssa::LoweringErrorKind::UnsupportedNode,
                ..
            })
        ),
        "an ordinary field alias is not evidence for a returned-field observer"
    );
    assert!(routed.is_empty(), "reject in the existing preflight");
}

#[test]
fn borrowed_field_comparison_handles_return_in_null_only_operand() {
    let source = r#"class Section(val text: String?) { deinit() {} }
class Owner(val selected: Section) { deinit() {} }
fun branch(borrow owner: Owner): borrow Section from owner = owner.selected
fun missing(): Nothing? = null
fun inspect(own owner: Owner, early: Boolean): Unit {
    borrow val alias = branch(owner)
    if (alias.text == (if (early) { return } else { missing() })) { println("equal") }
}
fun f(): Unit { inspect(Owner(Section(null)), true) }
"#;
    let (result, routed) = routes_from_entry(source, "f");
    let program = result.unwrap_or_else(|err| panic!("{err:?}; routes: {routed:?}"));
    assert!(
        routed
            .iter()
            .any(|name| name.starts_with("koven.p.inspect.d"))
    );
    crate::ssa::verify::verify_program(&program).expect("complete SSA verification");

    let unrelated = source.replace(
        "{ return }",
        r#"{ if (early) { println("unrelated") }; return }"#,
    );
    let (result, routed) = routes_from_entry(&unrelated, "f");
    assert!(matches!(
        result,
        Err(LoweringError {
            kind: crate::ssa::LoweringErrorKind::UnsupportedNode,
            ..
        })
    ));
    assert!(
        routed.is_empty(),
        "an unrelated preceding if still requires its own proof"
    );
}

#[test]
fn borrowed_field_comparison_keeps_result_across_array_for() {
    let source = r#"class Inner(val text: String?) { deinit() {} }
class Outer(val inner: Inner) { deinit() {} }
fun view(borrow outer: Outer): borrow Outer from outer = outer
fun missing(): Nothing? = null
fun f(): Unit {
    val owner = Outer(Inner(null))
    borrow val alias = view(owner)
    for (label in arrayOf("first", "second")) {
        if (alias.inner.text == missing()) { println(label) }
    }
}"#;
    let named = source.replace(
        r#"    for (label in arrayOf("first", "second"))"#,
        "    val labels = arrayOf(\"first\", \"second\")\n    for (label in labels)",
    );
    let nested = source.replace(
        r#"    for (label in arrayOf("first", "second")) {
        if (alias.inner.text == missing()) { println(label) }
    }"#,
        r#"    for (outer in arrayOf("outer")) {
        for (label in arrayOf("first", "second")) {
            if (alias.inner.text == missing()) { println(label) }
        }
    }"#,
    );
    for source in [source, &named, &nested] {
        let (result, routed) = routes_from_entry(source, "f");
        let program = result.unwrap_or_else(|err| panic!("{err:?}; routes: {routed:?}"));
        assert!(routed.iter().any(|name| name.starts_with("koven.p.f.d")));
        crate::ssa::verify::verify_program(&program).expect("complete SSA verification");
    }
    let unrelated = source.replace(
        "    for (label",
        "    for (other in arrayOf(\"other\")) { println(other) }\n    for (label",
    );
    let (result, routed) = routes_from_entry(&unrelated, "f");
    assert!(matches!(
        result,
        Err(LoweringError {
            kind: crate::ssa::LoweringErrorKind::UnsupportedNode,
            ..
        })
    ));
    assert!(
        routed.is_empty(),
        "one array observer cannot admit a sibling loop"
    );
}

#[path = "routing/map_lookup_elvis.rs"]
mod map_lookup_elvis;
mod map_when_membership;
#[path = "routing/singleton_exit.rs"]
mod singleton_exit;

#[path = "routing/nullable_nominal_field.rs"]
mod nullable_nominal_field;
#[path = "routing/nullable_scalar_field.rs"]
mod nullable_scalar_field;
#[path = "routing/recursive_class_refine.rs"]
mod recursive_class_refine;

// Phi IDs are not ownership roots. Check every real input on each block
// parameter, including backedges; a cycle without the expected concrete
// producer cannot satisfy the exact singleton root check.
pub(in crate::ssa) fn from_same_producer(
    function: &crate::ssa::model::Function,
    actual: EntityId,
    expected: EntityId,
) -> bool {
    use crate::ssa::borrow_memory_test_support::borrowed_cleanup_carrier::{incoming, parameter};
    use std::collections::BTreeSet;

    let mut pending = vec![actual];
    let mut visited = BTreeSet::new();
    let mut roots = BTreeSet::new();
    while let Some(entity) = pending.pop() {
        if !visited.insert(entity) {
            continue;
        }
        if let Some((block, slot)) = parameter(function, entity)
            && Some(block) != function.entry_block()
        {
            let predecessors = incoming(function, block);
            assert!(
                !predecessors.is_empty(),
                "transported column needs a predecessor"
            );
            for (_, edge) in predecessors {
                let input = edge.arguments[slot];
                assert_eq!(
                    function.entity(input).unwrap().ty,
                    function.entity(entity).unwrap().ty
                );
                pending.push(input);
            }
        } else {
            roots.insert(entity);
        }
    }
    roots == BTreeSet::from([expected])
}

#[test]
fn ordinary_literal_string_array_checks_element_and_provider_lifetimes() {
    use crate::ssa::model::LoanKind;

    // The original Char case and a different ordinary body with a conditional
    // use and multiple elements exercise the same provider boundary.
    let source = r#"fun f(value: Char): Unit {
    for (label in arrayOf("loop")) {
        println(label)
        println("<${value}${value}>")
    }
}
fun echo(show: Boolean): Unit {
    for (label in arrayOf("first", "second")) {
        if (show) { println(label) }
    }
}
fun main(): Unit { f('é'); echo(true); echo(false) }"#;
    let (program, routes) = routes_from_entry(source, "main");
    let program = program.expect("ordinary Unit lowers both bodies");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();

    for name in ["f", "echo"] {
        let function = program.modules[0]
            .functions
            .iter()
            .find(|function| function.name.starts_with(&format!("koven.p.{name}.d")))
            .expect("real function");
        assert!(routes.contains(&function.name), "{routes:?}");
        if name == "f" {
            assert_eq!(
                function
                    .instructions
                    .iter()
                    .filter(|i| matches!(i.operation, Operation::StringAppend { .. }))
                    .count(),
                3
            );
        }
        let construct = function
            .instructions
            .iter()
            .find(|i| matches!(i.operation, Operation::ContainerConstruct { .. }))
            .expect("one ordinary temporary array");
        let [EntityId::Value(owner)] = construct.results.as_slice() else {
            panic!("temporary array owner");
        };
        let place = function
            .instructions
            .iter()
            .find(|i| i.operation == Operation::RootPlace { owner: *owner })
            .unwrap();
        let [EntityId::Place(place)] = place.results.as_slice() else {
            panic!("array place")
        };
        let source = function
            .instructions
            .iter()
            .find(|i| {
                i.operation
                    == Operation::BorrowBegin {
                        place: *place,
                        kind: LoanKind::Shared,
                    }
            })
            .unwrap();
        let [EntityId::Loan(source)] = source.results.as_slice() else {
            panic!("source loan")
        };
        let elements = function
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::ContainerElementPlace { .. }))
            .collect::<Vec<_>>();
        let [element] = elements.as_slice() else {
            panic!("one element projection")
        };
        let Operation::ContainerElementPlace {
            owner: projected_from,
            ..
        } = element.operation
        else {
            unreachable!()
        };
        assert!(
            from_same_producer(function, projected_from, EntityId::Loan(*source)),
            "every body source column is transported from the original temporary array loan"
        );
        let [EntityId::Place(element_place)] = element.results.as_slice() else {
            panic!("element place")
        };
        let borrow = function
            .instructions
            .iter()
            .find(|i| {
                i.operation
                    == Operation::BorrowBegin {
                        place: *element_place,
                        kind: LoanKind::Shared,
                    }
            })
            .unwrap();
        let [EntityId::Loan(element)] = borrow.results.as_slice() else {
            panic!("element loan")
        };
        let element_ends = function
            .instructions
            .iter()
            .filter(|i| {
                matches!(i.operation, Operation::BorrowEnd { loan }
                if from_same_producer(function, EntityId::Loan(loan), EntityId::Loan(*element)))
            })
            .count();
        assert_eq!(element_ends, 1, "one physical end on loop fallthrough");

        let releases = function
            .blocks
            .iter()
            .filter_map(|block| {
                let ops = block
                    .instructions
                    .iter()
                    .map(|id| &function.instruction(*id).unwrap().operation)
                    .collect::<Vec<_>>();
                let drop = ops.iter().position(|op| matches!(**op, Operation::Drop { owner: dropped }
                    if from_same_producer(function, EntityId::Value(dropped), EntityId::Value(*owner))))?;
                let source_ends = ops.iter().take(drop).filter(|op| matches!(***op,
                    Operation::BorrowEnd { loan }
                    if from_same_producer(function, EntityId::Loan(loan), EntityId::Loan(*source))))
                    .count();
                assert_eq!(source_ends, 1, "retire the original array loan before dropping its owner");
                Some(drop)
            })
            .count();
        assert_eq!(releases, 1, "after source end on exhaustion only");
    }
    let run =
        crate::native_tests::emit_link_and_run("ordinary-literal-string-array.ko", source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &run,
        "loop\n<éé>\nfirst\nsecond\n".as_bytes(),
    );
}

#[test]
fn ordinary_shadowed_var_reassignment_updates_outer_debug_local() {
    let source = r#"fun f(a: Int): Int {
    var current = a + 1
    for (label in arrayOf("loop")) {
        val current = a + 10
        if (current > 0) {
            println(label)
        }
    }
    current = a + 2
    return current
}
fun main(): Unit {
    println("${f(32)}")
}"#;
    let (program, refined) = route(source);
    assert!(refined, "the ordinary sealed scalar/Array loop uses Refine");
    let program = program.expect("Refine shadowed reassignment lowers");
    let func = program
        .modules
        .iter()
        .flat_map(|module| &module.functions)
        .find(|function| function.name.starts_with("koven.p.f.d"))
        .expect("lowered function f");
    let currents: Vec<_> = func
        .debug_locals
        .iter()
        .filter(|local| local.name == "current")
        .collect();
    assert_eq!(
        currents.len(),
        2,
        "expected outer and inner `current` debug locals: {:?}",
        func.debug_locals
    );
    assert_eq!(
        currents[0].updates.len(),
        2,
        "outer `var current` must record both initial binding and post-block reassignment: {:?}",
        currents
    );
    assert_eq!(
        currents[1].updates.len(),
        1,
        "inner shadowing `val current` must keep only its own declaration update: {:?}",
        currents
    );

    // One independently retired literal String, used only after exhaustion.
    let held_source = source
        .replace(
            "var current = a + 1",
            "val held = \"outer\"\n    var current = a + 1",
        )
        .replace("current = a + 2\n", "println(held)\n    current = a + 2\n");
    let (held, refined) = route(&held_source);
    assert!(refined, "independent held owner uses Refine");
    crate::ssa::verify::verify_program(&held.expect("held-owner Refine lowers")).unwrap();
    let held_run =
        crate::native_tests::emit_link_and_run("shadowed-array-held.ko", &held_source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&held_run, b"loop\nouter\n34\n");
    // The exact second print now has a checked child-loan end; the owner
    // still retires only at the suffix. See the independent physical oracle.
    let shared_inside = held_source.replace(
        "println(label)",
        "println(label)\n            println(held)",
    );
    assert_ne!(shared_inside, held_source);
    let (lowered, refined) = route(&shared_inside);
    assert!(refined, "exact retained child loan selects ordinary Refine");
    crate::ssa::verify::verify_program(&lowered.expect("held-owner child loan lowers")).unwrap();
    let run = crate::native_tests::emit_link_and_run("shadowed-array-loop.ko", source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"loop\n34\n");
}

#[path = "routing_indexed_fields.rs"]
mod indexed_fields;

#[test]
fn floating_value_class_fields_use_their_declared_refined_projection_layouts() {
    use crate::ssa::model::{PlaceAccess, SsaTypeKind};

    let source = r#"
value class Reading(val marker: Int, val wide: Double, val narrow: Float)

fun f(narrow: Float, reading: Reading, expectedNarrow: Float?, expectedWide: Double?): Boolean {
    val local = Reading(7, 1.0, narrow)
    return local.narrow == expectedNarrow && reading.wide == expectedWide
}
"#;
    let (program, refined) = route(source);
    assert!(
        refined,
        "floating fields must lower in Refine with nullable comparisons"
    );
    let program = program.expect("both field copies lower");
    let module = &program.modules[0];
    let function = module
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.f.d"))
        .expect("entry function");
    let instructions = &function.instructions;
    let result_type = |id| {
        let ty = function
            .entity(id)
            .expect("instruction result")
            .ty
            .semantic_type();
        module.type_kind(ty).expect("result type")
    };
    assert!(instructions.iter().any(|instruction| {
        matches!(instruction.operation, Operation::AggregateProject { field: 2, .. })
            && matches!(instruction.results.as_slice(), [value] if result_type(*value) == &SsaTypeKind::Float32)
    }));

    let field = instructions
        .iter()
        .position(|instruction| {
            matches!(
                instruction.operation,
                Operation::SharedFieldLoan { field: 1, .. }
            )
        })
        .expect("the borrowed value class uses a field loan");
    let [EntityId::Loan(field_loan)] = instructions[field].results.as_slice() else {
        panic!("one field loan");
    };
    let read = &instructions[field + 1];
    assert!(
        matches!(read.operation, Operation::Read { source: PlaceAccess::Loan(loan) } if loan == *field_loan)
    );
    assert!(
        matches!(read.results.as_slice(), [value] if result_type(*value) == &SsaTypeKind::Float64)
    );
    assert!(
        matches!(instructions[field + 2].operation, Operation::BorrowEnd { loan } if loan == *field_loan)
    );
    crate::llvm::render_verified_program(&program).expect("floating field projections verify");
}
