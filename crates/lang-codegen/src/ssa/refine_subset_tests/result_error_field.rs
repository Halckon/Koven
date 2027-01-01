//! Narrowed owned Result class payloads use the same checked loan chain as class fields.
use super::*;
mod active_resource;
use crate::ssa::model::{EntityId, LoanKind, PlaceAccess};

#[test]
fn result_error_field_refines_and_ends_inner_loan_first() {
    const SOURCE: &str = r#"
class Failure(val code: Int)
fun result(ok: Boolean): Result<Int, Failure> {
    if (ok) { return Ok(17) }
    return Err(Failure(42))
}
fun f(ok: Boolean): Int {
    val r = result(ok)
    return when (r) {
        is Ok -> r.success
        is Err -> r.error.code
    }
}
"#;
    assert_result_class_field_loan(SOURCE, 1);
}

#[test]
fn result_success_field_refines_and_ends_inner_loan_first() {
    const SOURCE: &str = r#"
class Payload(val code: Int)
fun result(ok: Boolean): Result<Payload, Int> {
    if (ok) { return Ok(Payload(42)) }
    return Err(17)
}
fun f(ok: Boolean): Int {
    val r = result(ok)
    return when (r) {
        is Ok -> r.success.code
        is Err -> r.error
    }
}
"#;
    assert_result_class_field_loan(SOURCE, 0);
}

fn lower_refined_result(source: &str) -> Program {
    let mut sources = SourceMap::new();
    let (result_id, std_result) = parsed(
        &mut sources,
        "result.ko",
        include_str!("../../../../lang-std/koven/core/result.ko"),
    );
    let (source_id, file) = parsed(&mut sources, "p/main.ko", &format!("package p\n{source}"));
    let inputs = [
        SourceUnitInput::new("std", "koven/core/result.ko", result_id, &std_result),
        SourceUnitInput::new("root", "p/main.ko", source_id, &file),
    ];
    let (mut name_environment, type_environment) = standard_environments();
    name_environment
        .authorize_builtin_source(&sources, result_id)
        .unwrap();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    let entry = declaration(&names, "p", "f");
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
    assert!(
        routed.iter().any(|name| name.starts_with("koven.p.f.d")),
        "ordinary Unit must select Refine: {routed:?}"
    );
    let (program, _) = result.expect("active Result projection lowers");
    crate::ssa::verify::verify_program(&program).expect("loans and tagged ownership verify");
    crate::llvm::render_verified_program(&program).expect("program lowers to LLVM");
    program
}

fn assert_result_class_field_loan(source: &str, expected_variant: usize) {
    let program = lower_refined_result(source);
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .expect("f");
    let instructions = &function.instructions;
    let children: Vec<_> = instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::SharedHeapFieldLoan { .. }))
        .collect();
    let [child] = children.as_slice() else {
        panic!("one child field loan: {children:?}")
    };
    let Operation::SharedHeapFieldLoan { base: payload, .. } = child.operation else {
        unreachable!()
    };
    let [EntityId::Loan(field)] = child.results.as_slice() else {
        panic!("field loan")
    };
    let definition = |result| {
        instructions
            .iter()
            .find(|i| i.results.as_slice() == [result])
            .expect("SSA definition")
    };
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = definition(EntityId::Loan(payload)).operation
    else {
        panic!("field child borrows the active payload loan")
    };
    let Operation::FieldPlace {
        base: active_payload,
        ..
    } = definition(EntityId::Place(place)).operation
    else {
        panic!("the active payload is borrowed through its exact field place")
    };
    assert!(matches!(
        definition(EntityId::Place(active_payload)).operation,
        Operation::TaggedPayloadPlace { variant, .. } if variant == expected_variant
    ));
    let pos = |operation| {
        instructions
            .iter()
            .position(|i| i.operation == operation)
            .unwrap()
    };
    assert!(
        pos(Operation::Read {
            source: PlaceAccess::Loan(*field)
        }) < pos(Operation::BorrowEnd { loan: *field })
    );
    assert!(
        pos(Operation::BorrowEnd { loan: *field }) < pos(Operation::BorrowEnd { loan: payload })
    );
}

#[test]
fn result_success_value_class_direct_field_copies_active_payload_then_projects() {
    const SOURCE: &str = r#"
value class Payload(val code: Int)
fun result(ok: Boolean): Result<Payload, Int> {
    if (ok) { return Ok(Payload(42)) }
    return Err(17)
}
fun f(ok: Boolean): Int {
    val r = result(ok)
    return when (r) {
        is Ok -> r.success.code
        is Err -> r.error
    }
}
"#;
    let program = lower_refined_result(SOURCE);
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .expect("f");
    let instructions = &function.instructions;
    let [read] = instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::AggregateProject { .. }))
        .collect::<Vec<_>>()
        .try_into()
        .expect("one outer inline field projection");
    let Operation::AggregateProject {
        aggregate,
        field: 0,
    } = read.operation
    else {
        panic!("value class field index")
    };
    let definition = |result| {
        instructions
            .iter()
            .find(|i| i.results.as_slice() == [result])
            .expect("SSA definition")
    };
    let Operation::Read {
        source: PlaceAccess::Place(field),
    } = definition(EntityId::Value(aggregate)).operation
    else {
        panic!("payload was copied, not moved")
    };
    let Operation::FieldPlace {
        base: payload,
        field: 0,
    } = definition(EntityId::Place(field)).operation
    else {
        panic!("copy reads the declared Result payload field")
    };
    assert!(matches!(
        definition(EntityId::Place(payload)).operation,
        Operation::TaggedPayloadPlace { variant: 0, .. }
    ));
    assert!(
        !instructions
            .iter()
            .any(|i| matches!(i.operation, Operation::TaggedTake { .. }))
    );
}

/// SPEC-0961: a Borrow method receiver spelled `r.error` lends the active
/// payload field in place. It must not copy the MoveOnly class out of the
/// payload with `HeapFieldRead` (which the verifier rejects as InvalidModel).
#[test]
fn result_error_method_receiver_borrows_the_active_payload_field() {
    const SOURCE: &str = r#"
class Failure(val code: Int) {
    fun twice(): Int = code + code
}
fun result(ok: Boolean): Result<Int, Failure> {
    if (ok) { return Ok(17) }
    return Err(Failure(21))
}
fun f(ok: Boolean): Int {
    val r = result(ok)
    return when (r) {
        is Ok -> r.success
        is Err -> r.error.twice()
    }
}
"#;
    let program = lower_refined_result(SOURCE);
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .expect("f");
    let instructions = &function.instructions;
    assert!(
        !instructions
            .iter()
            .any(|i| matches!(i.operation, Operation::HeapFieldRead { .. })),
        "the receiver field must not be read out by value"
    );
    let definition = |result| {
        instructions
            .iter()
            .find(|i| i.results.as_slice() == [result])
            .expect("SSA definition")
    };
    let [receiver] = instructions
        .iter()
        .filter_map(|i| match i.operation {
            Operation::DirectCall {
                receiver: Some(EntityId::Loan(loan)),
                ..
            } => Some(loan),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one receiver call")
    };
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = definition(EntityId::Loan(receiver)).operation
    else {
        panic!("receiver is a shared loan")
    };
    let Operation::FieldPlace { base, .. } = definition(EntityId::Place(place)).operation else {
        panic!("receiver borrows the exact payload field place")
    };
    assert!(matches!(
        definition(EntityId::Place(base)).operation,
        Operation::TaggedPayloadPlace { variant: 1, .. }
    ));
}

#[test]
fn result_success_value_class_c4_reads_before_exact_carrier_drop() {
    use crate::ssa::model::TerminatorKind;

    const SOURCE: &str = r#"
value class Payload(val code: Int)
fun result(ok: Boolean): Result<Payload, String> {
    if (ok) { return Ok(Payload(42)) }
    return Err("failure")
}
fun f(ok: Boolean): Int {
    val r = result(ok)
    if (r is Ok) { return r.success.code }
    return 17
}
"#;
    let program = lower_refined_result(SOURCE);
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .expect("f");
    let instructions = &function.instructions;
    let [project] = instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::AggregateProject { .. }))
        .collect::<Vec<_>>()
        .try_into()
        .expect("one scalar projection from the copied value-class snapshot");
    let Operation::AggregateProject {
        aggregate,
        field: 0,
    } = project.operation
    else {
        panic!("exact value-class field");
    };
    let definition = |result| {
        instructions
            .iter()
            .find(|i| i.results.as_slice() == [result])
            .unwrap()
    };
    let snapshot = definition(EntityId::Value(aggregate));
    let Operation::Read {
        source: PlaceAccess::Place(field),
    } = snapshot.operation
    else {
        panic!("copy only the active payload field");
    };
    let Operation::FieldPlace { base, field: 0 } = definition(EntityId::Place(field)).operation
    else {
        panic!("exact payload field");
    };
    let Operation::TaggedPayloadPlace { owner, variant: 0 } =
        definition(EntityId::Place(base)).operation
    else {
        panic!("only the active Ok tag is read");
    };
    // The fixture creates only the one tagged carrier of this SSA type.
    // Edges may forward it under another SSA identity.
    let owner_ty = function.entity(EntityId::Value(owner)).unwrap().ty;
    let carrier = |owner| function.entity(EntityId::Value(owner)).unwrap().ty == owner_ty;
    let mut pending = vec![(function.entry_block().unwrap(), false, 0, 0)];
    let mut exits = Vec::new();
    while let Some((block, mut copied, mut drops, depth)) = pending.pop() {
        assert!(depth < function.blocks.len(), "the fixture is acyclic");
        let block = function.block(block).unwrap();
        for &id in &block.instructions {
            let instruction = function.instruction(id).unwrap();
            if id == snapshot.id {
                assert!(
                    !copied && drops == 0,
                    "read the payload once before carrier drop"
                );
                copied = true;
            }
            match instruction.operation {
                Operation::Drop { owner } if carrier(owner) => drops += 1,
                Operation::Consume { owner } | Operation::TaggedTake { owner, .. }
                    if carrier(owner) =>
                {
                    panic!("the active read must not consume the carrier")
                }
                Operation::Read { .. } | Operation::Copy { .. } => {
                    assert!(
                        !instruction.results.iter().any(
                            |result| matches!(result, EntityId::Value(value) if carrier(*value)),
                        ),
                        "do not copy the whole MoveOnly carrier"
                    );
                }
                _ => {}
            }
        }
        match &block.terminator.as_ref().unwrap().kind {
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } => {
                pending.push((when_true.target, copied, drops, depth + 1));
                pending.push((when_false.target, copied, drops, depth + 1));
            }
            TerminatorKind::Branch(edge) => pending.push((edge.target, copied, drops, depth + 1)),
            TerminatorKind::Return { .. } => {
                assert_eq!(
                    drops, 1,
                    "exactly one owner drop, including the Err(String) path"
                );
                exits.push(copied);
            }
            other => panic!("unexpected path in the two-return fixture: {other:?}"),
        }
    }
    exits.sort_unstable();
    assert_eq!(exits, [false, true]);
}

#[test]
fn result_error_field_nullable_string_call_releases_child_before_payload() {
    let program = lower_refined_result(
        r#"
class Failure(val path: String?)
fun absent(path: String?): Boolean = path == null
fun result(): Result<Int, Failure> = Err(Failure(null))
fun f(): Unit {
    val r = result()
    if (r is Err) { if (absent(r.error.path)) { println("absent") } }
}
"#,
    );
    let instructions = &program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .unwrap()
        .instructions;
    assert!(
        !instructions
            .iter()
            .any(|i| matches!(i.operation, Operation::TaggedTake { .. }))
    );
    let start = instructions
        .iter()
        .position(|i| matches!(i.operation, Operation::SharedHeapFieldLoan { .. }))
        .unwrap();
    let [field, call, end_field, end_parent, ..] = &instructions[start..] else {
        panic!("missing field call cleanup");
    };
    let (Operation::SharedHeapFieldLoan { base, field: 0 }, [EntityId::Loan(child)]) =
        (&field.operation, field.results.as_slice())
    else {
        panic!("expected the nullable path loan")
    };
    assert!(
        matches!(&call.operation, Operation::DirectCall { receiver: None, arguments, .. }
        if arguments == &[EntityId::Loan(*child)])
    );
    assert_eq!(end_field.operation, Operation::BorrowEnd { loan: *child });
    assert_eq!(end_parent.operation, Operation::BorrowEnd { loan: *base });
}

#[test]
fn result_error_field_lends_only_the_selected_string_to_print() {
    for branch in [
        "if (r is Err) { println(r.error.message) } else {}",
        "when (r) { is Err -> println(r.error.message); is Ok -> {} }",
    ] {
        let source = format!(
            r#"
class Failure(val code: Int, val message: String)
fun result(ok: Boolean): Result<Int, Failure> {{
    if (ok) {{ return Ok(17) }}
    return Err(Failure(42, "failed"))
}}
fun f(ok: Boolean): Unit {{
    val r = result(ok)
    {branch}
}}
"#
        );
        let program = lower_refined_result(&source);
        let instructions = &program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.starts_with("koven.p.f.d"))
            .unwrap()
            .instructions;
        assert!(
            !instructions
                .iter()
                .any(|i| matches!(i.operation, Operation::TaggedTake { .. }))
        );
        let mut tags = instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::TaggedPayloadPlace { .. }));
        let tagged = tags.next().expect("an active payload place is projected");
        assert!(tags.next().is_none());
        let relevant: Vec<_> = instructions
            .iter()
            .filter(|i| {
                i.block == tagged.block
                    && matches!(
                        i.operation,
                        Operation::TaggedPayloadPlace { .. }
                            | Operation::BorrowBegin { .. }
                            | Operation::SharedHeapFieldLoan { .. }
                            | Operation::PrintString { .. }
                            | Operation::BorrowEnd { .. }
                            | Operation::TaggedTake { .. }
                    )
            })
            .collect();
        let [tag, begin, child, print, end_child, end_parent] = relevant.as_slice() else {
            panic!("unexpected active field loan chain: {relevant:?}")
        };
        assert!(matches!(
            tag.operation,
            Operation::TaggedPayloadPlace { variant: 1, .. }
        ));
        assert!(matches!(
            begin.operation,
            Operation::BorrowBegin {
                kind: LoanKind::Shared,
                ..
            }
        ));
        let Operation::SharedHeapFieldLoan { base, field: 1 } = child.operation else {
            panic!("second field of the active class")
        };
        assert_eq!(begin.results.as_slice(), &[EntityId::Loan(base)]);
        let Operation::PrintString { value } = print.operation else {
            panic!("print borrows the projected String")
        };
        assert_eq!(child.results.as_slice(), &[EntityId::Loan(value)]);
        assert_eq!(end_child.operation, Operation::BorrowEnd { loan: value });
        assert_eq!(end_parent.operation, Operation::BorrowEnd { loan: base });
    }
}

#[test]
fn tests_temporary_result_before_dropping_the_carrier() {
    for producer in ["result(ok)", "(result(ok))"] {
        let program = lower_refined_result(&format!(
            r#"
fun result(ok: Boolean): Result<Int, String> {{
    if (ok) {{ return Ok(17) }}
    return Err("failure")
}}
fun f(ok: Boolean): Boolean {{
    if ({producer} is Ok) return true
    return false
}}
"#,
        ));
        let f = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.starts_with("koven.p.f.d"))
            .unwrap();
        let mut events = f.instructions.iter().filter_map(|i| match i.operation {
            Operation::TaggedDiscriminant { owner } => Some((true, owner)),
            Operation::Drop { owner } => Some((false, owner)),
            _ => None,
        });
        let Some((true, carrier)) = events.next() else {
            panic!("tag must precede cleanup")
        };
        assert_eq!(events.next(), Some((false, carrier)));
        assert_eq!(events.next(), None, "only the tested carrier is retired");
    }
}

#[test]
fn reads_result_field_before_diverging_after_the_join() {
    lower_refined_result(
        r#"
enum class Code { Problem, Other }
class Failure(val code: Code)
fun result(ok: Boolean): Result<Int, Failure> {
    if (ok) { return Ok(17) }
    return Err(Failure(Code.Problem))
}
fun f(ok: Boolean): Nothing {
    val r = result(ok)
    val invalid = when (r) {
        is Ok -> false
        is Err -> r.error.code == Code.Problem
    }
    println("${invalid}")
    error("stop")
}
"#,
    );
}

#[test]
fn diverging_error_guard_leaves_only_the_success_payload() {
    lower_refined_result(
        r#"
fun result(ok: Boolean): Result<Int, Int> {
    if (ok) { return Ok(11) }
    return Err(17)
}
fun f(ok: Boolean): Int {
    val r = result(ok)
    if (r is Err) error("failed")
    return r.success
}
"#,
    );
}

#[test]
fn diverging_error_guard_can_still_test_the_result_again() {
    lower_refined_result(
        r#"
fun result(ok: Boolean): Result<Int, Int> {
    if (ok) { return Ok(11) }
    return Err(17)
}
fun f(ok: Boolean): Int {
    val r = result(ok)
    if (r is Err) error("failed")
    if (r is Ok) return r.success
    return 0
}
"#,
    );
}
