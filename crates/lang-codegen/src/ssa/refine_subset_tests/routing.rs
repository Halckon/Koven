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

    let lower = |provider, reverse, loop_refined| {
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
        assert_eq!(
            routes.contains(&loop_messages.name),
            loop_refined,
            "{routes:?}"
        );
        routes.sort();
        (render_program(&program), routes)
    };
    assert_eq!(lower(provider, false, true), lower(provider, true, true));
    // A real Break edge lacks the normal fallthrough/cleanup-only contract.
    let break_provider = provider.replace("{ println(s) }", "{ println(s); break }");
    assert_ne!(break_provider, provider);
    assert_eq!(
        lower(&break_provider, false, false),
        lower(&break_provider, true, false)
    );
}

#[test]
fn nullable_float_equality_uses_both_routes_and_guards_payload_reads() {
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
            Some(false),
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
    assert!(
        !refined,
        "preserve a live Compatibility projection oracle outside the standalone loop"
    );
    let fallback = fallback.expect("Compatibility lowers the same projection and Break");
    for (program, expected_projections) in [(original, 3), (breaking, 3), (fallback, 2)] {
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

#[path = "routing/singleton_exit.rs"]
mod singleton_exit;

// Phi IDs are not ownership roots. Check every real input on each block
// parameter, including backedges; a cycle without the expected concrete
// producer cannot satisfy the exact singleton root check.
pub(super) fn from_same_producer(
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
fn compatibility_shadowed_var_reassignment_updates_outer_debug_local() {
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
    assert!(!refined, "this ordinary loop must use Compatibility");
    let program = program.expect("Compatibility shadowed reassignment lowers");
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
}

#[test]
fn indexed_copy_field_uses_checked_element_and_releases_owner_after_read() {
    use crate::native_tests::boxed_enum_tests::unit_source::SourceRejectionKind;
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations, unit_source::UnitSource,
        },
        ssa::{
            model::{LoanKind, Operation, PlaceAccess},
            refine::observe_routing,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{OwnershipDeferredReason, UnitDropPoint, UnitDropTarget},
    };

    let source = r#"
class Holder(val n: Int)
fun indexed(xsUnused: Int, own xs: List<Holder>, i: Int): Int {
    return xs[i].n
}
fun main(): Unit {
    if (indexed(0, listOf(Holder(17), Holder(41)), 1) == 41) {
        println("selected")
    }
}
"#;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("indexed-copy-source.ko", source)
        } else {
            UnitSource::analyze("indexed-copy-source.ko", source)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let drops = unit.ownership().drops();
        let [(member, owner)] = drops
            .iter()
            .filter_map(|drop| {
                let UnitDropPoint::AfterExpression(member) = drop.point() else {
                    return None;
                };
                let UnitDropTarget::Named(owner) = drop.target() else {
                    return None;
                };
                (unit.ownership().indexed_copy_field_owner(member) == Some(owner))
                    .then_some((member, owner))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual indexed member drop");
        };
        let node = unit
            .parsed()
            .ast()
            .expressions()
            .get(member.expression())
            .unwrap();
        assert_eq!(unit.sources().slice(node.span()), Ok("xs[i].n"));
        assert_eq!(
            drops
                .iter()
                .filter(|drop| drop.target() == UnitDropTarget::Named(owner))
                .count(),
            1
        );

        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.expect("ordinary source lowers");
        let f = program
            .module(entry.module())
            .unwrap()
            .functions
            .iter()
            .find(|func| func.name.contains(".indexed.d"))
            .unwrap();
        assert!(routes.contains(&f.name), "{routes:?}");
        let [block] = f.blocks.as_slice() else {
            panic!("the checked place has one ordinary SSA block");
        };
        let [
            EntityId::Loan(unused),
            EntityId::Value(expected_owner),
            EntityId::Loan(formal_index),
        ] = block.parameters.as_slice()
        else {
            panic!("expected Borrow Int, owned List, Borrow Int ABI");
        };
        assert_ne!(
            unused, formal_index,
            "the two Int formals are distinct loans"
        );
        let [index_read, place, begin, read, end, drop] = f.instructions.as_slice() else {
            panic!("exact normal indexed read chain: {:?}", f.instructions);
        };
        let Operation::ContainerElementPlace { owner, index } = place.operation else {
            panic!("checked element")
        };
        assert_eq!(
            index_read.operation,
            Operation::Read {
                source: PlaceAccess::Loan(*formal_index)
            },
        );
        let Origin::Source(index_read_span) = index_read.origin else {
            panic!("index read retains its sole source operand");
        };
        assert_eq!(unit.sources().slice(index_read_span), Ok("i"));
        assert_eq!(index_read.results, [EntityId::Value(index)]);
        assert_eq!(owner, EntityId::Value(*expected_owner));
        let Operation::BorrowBegin {
            place: borrowed_place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            panic!("actual shared loan")
        };
        let Operation::HeapFieldRead { receiver, field: 0 } = read.operation else {
            panic!("Copy field read")
        };
        assert_eq!(place.results, [EntityId::Place(borrowed_place)]);
        assert_eq!(begin.results, [EntityId::Loan(receiver)]);
        assert_eq!(end.operation, Operation::BorrowEnd { loan: receiver });
        let EntityId::Value(owner) = owner else {
            panic!("owned List ABI")
        };
        assert_eq!(drop.operation, Operation::Drop { owner });
        let [EntityId::Value(field_value)] = read.results.as_slice() else {
            panic!("one Copy field result");
        };
        let TerminatorKind::Return { values } = &block.terminator.as_ref().unwrap().kind else {
            panic!("return the actual read value");
        };
        assert_eq!(values, &[*field_value]);
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(
            &run_counted_allocations(&llvm, 3),
            b"selected
",
        );
    }

    // Other computed indices still have no narrow field-read permission.
    let outside = source.replace("xs[i].n", "xs[i - 1].n");
    let rejection = UnitSource::analyze("indexed-copy-computed.ko", &outside)
        .err()
        .expect("unproved computed index stays deferred");
    let SourceRejectionKind::IncompleteBasicOwnership(rejected) = rejection.kind else {
        panic!("only ownership admission rejects the computed index");
    };
    let [deferred] = rejected.owned.deferred() else {
        panic!("exact deferred indexed member");
    };
    assert_eq!(deferred.reason(), OwnershipDeferredReason::IndexPlace);
    assert_eq!(
        rejected
            .owned
            .indexed_copy_field_owner(deferred.expression()),
        None
    );

    let invalid = source.replace("xs[i].n", "xs[false].n");
    let rejection = UnitSource::analyze("indexed-copy-bad-index.ko", &invalid)
        .err()
        .expect("Boolean index is invalid");
    assert!(
        rejection
            .report
            .diagnostics
            .iter()
            .any(|(stage, diagnostic)| {
                *stage == "types" && diagnostic.code().to_string() == "L0128"
            })
    );
}

#[test]
fn literal_index_reads_the_resolved_foreign_field_in_either_input_order() {
    use crate::{
        native_tests::boxed_enum_tests::{assert_success, run_counted_allocations},
        ssa::model::{LoanKind, ScalarConstant},
    };
    use lang_frontend::{ownership_checking::UnitDropPoint, type_checking::UnitExpressionId};
    let provider = "package q
class Holder(val padding: Int, val n: Int)";
    let consumer = r#"
package p
import q.Holder
fun indexed(own xs: List<Holder>): Int {
    return xs[1].n
}
fun entry(): Unit {
    if (indexed(listOf(Holder(101, 17), Holder(202, 41))) == 41) {
        println("selected")
    }
}
"#;
    for reverse in [false, true] {
        let mut sources = SourceMap::new();
        let (caller_id, caller) = parsed(&mut sources, "p/read.ko", consumer);
        let (holder_id, holders) = parsed(&mut sources, "q/holders.ko", provider);
        let mut inputs = [
            SourceUnitInput::new("root", "p/read.ko", caller_id, &caller),
            SourceUnitInput::new("root", "q/holders.ko", holder_id, &holders),
        ];
        if reverse {
            inputs.reverse();
        }
        let (name_environment, type_environment) = standard_environments();
        let (names, typed, owned) =
            analyze(&sources, &inputs, &name_environment, &type_environment);
        let source_unit = |id| {
            names
                .names()
                .source_units()
                .iter()
                .find(|unit| unit.resolution().source_id() == id)
                .unwrap()
                .source_unit()
        };
        let caller_unit = source_unit(caller_id);
        let holder_unit = source_unit(holder_id);
        assert_ne!(caller_unit, holder_unit);
        let [(local, _)] = caller
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| sources.slice(node.span()) == Ok("xs[1].n"))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one literal indexed field in the actual caller AST");
        };
        let member = UnitExpressionId::new(caller_unit, local);
        let projection = typed.types().aggregate_projection(member).unwrap();
        assert_eq!(projection.field().source_unit(), holder_unit);
        let owner = owned.ownership().indexed_copy_field_owner(member).unwrap();
        assert_eq!(owner.source_unit(), caller_unit);
        assert_eq!(
            owned
                .ownership()
                .drops()
                .iter()
                .filter(|drop| {
                    drop.point() == UnitDropPoint::AfterExpression(member)
                        && drop.target()
                            == lang_frontend::ownership_checking::UnitDropTarget::Named(owner)
                })
                .count(),
            1,
        );
        let entry = declaration(&names, "p", "entry");
        let (result, routes) = observe_routing(|| {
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
        let (program, entry) = result.expect("foreign field read lowers");
        let function = program
            .module(entry.module())
            .unwrap()
            .functions
            .iter()
            .find(|f| f.name.starts_with("koven.p.indexed.d"))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        let [index, address, begin, read, end, drop] = function.instructions.as_slice() else {
            panic!(
                "one actual literal checked index and cleanup: {:?}",
                function.instructions
            );
        };
        assert_eq!(
            index.operation,
            Operation::Constant(ScalarConstant::Integer(1))
        );
        let Operation::ContainerElementPlace {
            owner: EntityId::Value(owner),
            index: used,
        } = address.operation
        else {
            panic!("checked owned list address");
        };
        assert_eq!(index.results, [EntityId::Value(used)]);
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            panic!("borrow actual selected element");
        };
        assert_eq!(address.results, [EntityId::Place(place)]);
        let Operation::HeapFieldRead { receiver, field: 1 } = read.operation else {
            panic!("use foreign Holder.n, not the field at physical offset zero");
        };
        assert_eq!(begin.results, [EntityId::Loan(receiver)]);
        assert_eq!(end.operation, Operation::BorrowEnd { loan: receiver });
        assert_eq!(drop.operation, Operation::Drop { owner });
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(
            &run_counted_allocations(&llvm, 3),
            b"selected
",
        );
    }
}
