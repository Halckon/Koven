//! Class String interpolation appends through a scoped shared field loan.
use super::*;
use crate::ssa::model::EntityId;

#[test]
fn interpolation_class_string_uses_child_of_imported_borrow_until_append() {
    let (program, refined) = route(
        r#"class Token(val label: String)
fun f(borrow token: Token): String = "[${token.label}]""#,
    );
    assert!(refined, "ordinary Unit must route to Refine");
    let program = program.expect("borrowed String field lowers");
    crate::ssa::verify::verify_program(&program).expect("verify the loan lifetime");
    crate::llvm::render_verified_program(&program).expect("verify LLVM");
    let f = program.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.f.d"))
        .unwrap();
    let imported = f.blocks[0].parameters[0];
    let EntityId::Loan(parent) = imported else {
        panic!("Borrow parameter is a loan")
    };
    let child = f
        .instructions
        .iter()
        .find(|i| matches!(i.operation, Operation::SharedHeapFieldLoan { base, field: 0 } if base == parent))
        .expect("borrow of token.label");
    let [EntityId::Loan(loan)] = child.results.as_slice() else {
        panic!("the projection must yield a child loan")
    };
    let append = f.instructions.iter().position(|i| {
        matches!(i.operation, Operation::StringAppend { fragment: EntityId::Loan(fragment), .. } if fragment == *loan)
    }).expect("append uses the field loan instead of moving or cloning the field");
    let end = f
        .instructions
        .iter()
        .position(|i| i.operation == Operation::BorrowEnd { loan: *loan })
        .unwrap();
    assert!(append < end);
    assert!(
        !f.instructions
            .iter()
            .any(|i| i.operation == Operation::BorrowEnd { loan: parent })
    );
}
