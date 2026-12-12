//! Narrowed owned Result Err payloads use the same checked loan chain as class fields.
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
    let mut sources = SourceMap::new();
    let (result_id, std_result) = parsed(
        &mut sources,
        "result.ko",
        include_str!("../../../../lang-std/koven/core/result.ko"),
    );
    let (source_id, file) = parsed(&mut sources, "p/main.ko", &format!("package p\n{SOURCE}"));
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
    let (program, _) = result.expect("active Err projection lowers");
    crate::ssa::verify::verify_program(&program).expect("loans and tagged ownership verify");
    crate::llvm::render_verified_program(&program).expect("program lowers to LLVM");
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
        panic!("field child borrows the Err payload loan")
    };
    let Operation::FieldPlace {
        base: active_payload,
        ..
    } = definition(EntityId::Place(place)).operation
    else {
        panic!("Err is borrowed through its actual field place")
    };
    assert!(matches!(
        definition(EntityId::Place(active_payload)).operation,
        Operation::TaggedPayloadPlace { .. }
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
