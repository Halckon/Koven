//! Authenticated imported loans for String output followed by an owned Int copy.
use super::{Operation, routing::routes_with_sibling};
use crate::ssa::{
    model::{EntityId, EntityType, LoanKind, PlaceAccess, TerminatorKind},
    verify::verify_program,
};

const SUPPORT: &str = r#"
fun bound(label: String, value: Int): Int {
    println(label)
    return value
}
"#;
const CALLER: &str = r#"
import q.bound
fun entry(): Int = bound("source", 7)
"#;

#[test]
fn imported_string_print_before_int_copy_uses_the_exact_incoming_loans() {
    for reverse in [false, true] {
        let (result, routes) = routes_with_sibling(CALLER, SUPPORT, reverse);
        let program = result.expect("ordinary Project Unit");
        verify_program(&program).expect("verified ownership and SSA");
        let function = program
            .modules
            .iter()
            .flat_map(|module| &module.functions)
            .find(|function| function.name.starts_with("koven.q.bound.d"))
            .expect("the authenticated source callable");
        assert!(routes.contains(&function.name), "{routes:?}");

        let block = function
            .entry_block()
            .and_then(|id| function.block(id))
            .expect("entry block");
        let [EntityId::Loan(label), EntityId::Loan(scalar)] = block.parameters.as_slice() else {
            panic!("two actual ABI loans");
        };
        assert_ne!(label, scalar);
        for loan in [*label, *scalar] {
            assert!(matches!(
                function
                    .entity(EntityId::Loan(loan))
                    .map(|entity| entity.ty),
                Some(EntityType::Loan {
                    kind: LoanKind::Shared,
                    ..
                })
            ));
        }
        let Some(term) = &block.terminator else {
            panic!("terminal return");
        };
        let TerminatorKind::Return { values } = &term.kind else {
            panic!("owned Int return");
        };
        let [value] = values.as_slice() else {
            panic!("one result");
        };
        let mut proof = Vec::new();
        for instruction in block
            .instructions
            .iter()
            .map(|&id| function.instruction(id).unwrap())
        {
            match instruction.operation {
                Operation::PrintString { value: loan } => {
                    assert_eq!(loan, *label);
                    proof.push("print");
                }
                Operation::Read {
                    source: PlaceAccess::Loan(loan),
                } if loan == *scalar => {
                    assert_eq!(instruction.results.as_slice(), &[EntityId::Value(*value)]);
                    proof.push("read");
                }
                Operation::BorrowEnd { loan } if loan == *label || loan == *scalar => {
                    panic!("callee cannot end an imported loan");
                }
                Operation::Drop { .. } => panic!("the body owns no resource"),
                _ => {}
            }
        }
        assert_eq!(proof, ["print", "read"]);
    }
}

#[test]
fn imported_string_print_int_copy_does_not_admit_an_extra_effect() {
    let extra = SUPPORT.replace(
        "    return value",
        "    println(label)
    return value",
    );
    for reverse in [false, true] {
        let (result, routes) = routes_with_sibling(CALLER, &extra, reverse);
        let program = result.expect("the existing path still handles the legal program");
        verify_program(&program).expect("verified compatibility program");
        assert!(
            !routes.iter().any(|r| r.starts_with("koven.q.bound.d")),
            "{routes:?}"
        );
    }
}

#[test]
fn imported_string_print_before_int_literal_uses_the_exact_incoming_loan() {
    use crate::ssa::model::ScalarConstant;

    let support = SUPPORT
        .replace(", value: Int", "")
        .replace("return value", "return 7");
    let caller = CALLER.replace(", 7)", ")");
    for reverse in [false, true] {
        let (program, routes) = routes_with_sibling(&caller, &support, reverse);
        let program = program.expect("ordinary Project Unit");
        verify_program(&program).unwrap();
        let function = program
            .modules
            .iter()
            .flat_map(|m| &m.functions)
            .find(|f| f.name.starts_with("koven.q.bound.d"))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        let [block] = function.blocks.as_slice() else {
            panic!("straight-line body");
        };
        let [EntityId::Loan(label)] = block.parameters.as_slice() else {
            panic!("actual incoming loan");
        };
        assert!(matches!(
            function.entity(EntityId::Loan(*label)).map(|e| e.ty),
            Some(EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            })
        ));
        let [print, constant] = block.instructions.as_slice() else {
            panic!("only print and literal; no additional loan ends or drops");
        };
        assert_eq!(
            function.instruction(*print).unwrap().operation,
            Operation::PrintString { value: *label }
        );
        let constant = function.instruction(*constant).unwrap();
        assert_eq!(
            constant.operation,
            Operation::Constant(ScalarConstant::Integer(7))
        );
        let [EntityId::Value(result)] = constant.results.as_slice() else {
            panic!("literal produces an owned Int");
        };
        assert!(matches!(&block.terminator.as_ref().unwrap().kind,
            TerminatorKind::Return { values } if values.as_slice() == [*result]));
    }
}
