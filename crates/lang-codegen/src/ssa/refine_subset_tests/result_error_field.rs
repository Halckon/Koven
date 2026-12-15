//! Narrowed owned Result class payloads use the same checked loan chain as class fields.
use super::*;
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
