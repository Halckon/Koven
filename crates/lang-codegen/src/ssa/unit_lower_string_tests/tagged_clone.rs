//! Cloning a String from a known active tagged payload.

use super::{EntityId, Operation};

#[test]
fn tagged_string_clone_borrows_the_declared_active_payload() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use crate::ssa::model::LoanKind;

    let source = UnitSource::analyze(
        "tagged_clone.ko",
        r#"
enum class Report { Ready, Failure(code: Int, detail: String) }
fun save(own report: Report): String = when (report) {
    is Report.Ready -> ""
    is Report.Failure -> (report.detail).clone()
}
"#,
    )
    .expect("typed clone of the active field");
    source.assert_frontend_clean();
    let save = source.declaration("save", lang_frontend::name_resolution::SymbolKind::Function);
    let (program, entry) = source.lower_entry(save).expect("verified tagged clone");
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let instructions = &function.instructions;
    let (clone, loan) = instructions
        .iter()
        .enumerate()
        .find_map(|(index, instruction)| match instruction.operation {
            Operation::StringClone { source } => Some((index, source)),
            _ => None,
        })
        .expect("StringClone consumes the shared payload loan");
    let definition = |result| {
        instructions[..clone]
            .iter()
            .find(|instruction| instruction.results == [result])
            .map(|instruction| &instruction.operation)
            .expect("the clone's inputs are available")
    };
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = definition(EntityId::Loan(loan))
    else {
        panic!("the clone borrows the original String place");
    };
    let Operation::FieldPlace { base, field: 1 } = definition(EntityId::Place(*place)) else {
        panic!("the source is the Failure case's declared detail field");
    };
    assert!(matches!(
        definition(EntityId::Place(*base)),
        Operation::TaggedPayloadPlace { variant: 1, .. }
    ));
    let end = instructions[clone + 1..]
        .iter()
        .find(|instruction| {
            matches!(instruction.operation, Operation::BorrowEnd { loan: ended } if ended == loan)
        })
        .expect("the shared field loan ends after StringClone");
    assert_eq!(end.block, instructions[clone].block);
    crate::ssa::verify::verify_program(&program).expect("tagged clone SSA verifies");
    crate::llvm::render_verified_program(&program).expect("tagged clone LLVM verifies");
}
