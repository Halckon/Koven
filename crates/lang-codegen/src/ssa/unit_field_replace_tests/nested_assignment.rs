//! SPEC-0952：多层成员路径赋值的独占字段借用链 verifier 合同。
use super::*;
use crate::ssa::{
    model::LoanId,
    verify::{VerifyErrorKind, verify_program},
};

/// 局部根与 Inout 参数根的借用链各自通过验证；把中间字段借用提前到叶借用之前结束
/// （父借用在子借用仍活跃时结束）必须被拒绝，证明放宽的基准入没有放过悬垂子借用。
#[test]
fn unit_nested_field_assignment_verifier_rejects_ending_a_parent_before_its_leaf() {
    let source = r#"
        class Leaf(var n: Int)
        class Mid(var leaf: Leaf)
        class Top(var mid: Mid)
        fun set(inout t: Top): Unit { t.mid.leaf.n = 7 }
        fun entry(): Unit {
            var o = Top(Mid(Leaf(1)))
            o.mid.leaf.n = 5
            set(&o)
        }
    "#;
    for callable in ["test.entry.", "test.set."] {
        let (mut program, _) = lower(source, false).unwrap();
        verify_program(&program).unwrap();
        let function = program.modules[0]
            .functions
            .iter_mut()
            .find(|function| function.name.contains(callable))
            .unwrap();
        // 借用链形如 `l_mid = field_loan(root, 0)`、`l_leaf = field_loan(l_mid, 0)`。
        let chain: Vec<LoanId> = function
            .instructions
            .iter()
            .filter(|instruction| {
                matches!(
                    instruction.operation,
                    Operation::ExclusiveHeapFieldLoan { .. }
                )
            })
            .map(|instruction| match instruction.results.as_slice() {
                [crate::ssa::model::EntityId::Loan(loan)] => *loan,
                _ => panic!("one field loan result"),
            })
            .collect();
        let [middle, leaf]: [LoanId; 2] = chain.try_into().expect("two nested field loans");
        let ends: Vec<_> = function
            .instructions
            .iter_mut()
            .filter_map(|instruction| match &mut instruction.operation {
                Operation::BorrowEnd { loan } if *loan == middle || *loan == leaf => Some(loan),
                _ => None,
            })
            .collect();
        let [first, second]: [&mut LoanId; 2] = ends.try_into().expect("leaf then middle end");
        assert_eq!((*first, *second), (leaf, middle), "{callable}");
        (*first, *second) = (middle, leaf);
        assert!(
            verify_program(&program)
                .unwrap_err()
                .errors
                .iter()
                .any(|error| matches!(
                    error.kind,
                    VerifyErrorKind::LoanDependencyActive { parent, .. } if parent == middle
                )),
            "{callable}"
        );
    }
}
