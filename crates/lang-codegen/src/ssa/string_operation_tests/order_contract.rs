//! SPEC-0962 复审：`StringCompare` 的 verifier 负例。只接受两个同型非空 String view、四个排序
//! 运算符与 Boolean 结果；可空 String view、相等运算符或非 Boolean 结果都必须被拒绝。
use super::*;
use crate::ssa::model::ComparisonOperator;

/// `corruption` 为空时构造合法的 `left < right`；否则按名称破坏一个维度。
fn order_program(corruption: &str) -> Program {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("string-order");
    let module = program.module_mut(module_id).unwrap();
    let boolean = module.intern_type(SsaTypeKind::Boolean);
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let string = module.add_string_owner_type();
    let nullable = module.add_inline_nullable_type(string).unwrap();
    let id = module
        .add_function("order", Vec::new(), origin.clone())
        .unwrap();
    let function = module.function_mut(id).unwrap();
    let shared = |target| EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    };
    let entry = function
        .add_block(
            vec![shared(string), shared(string), shared(nullable)],
            origin.clone(),
        )
        .unwrap();
    let [left, right, maybe] = function.block(entry).unwrap().parameters[..] else {
        panic!("three block parameters");
    };
    let operator = if corruption == "equal-operator" {
        ComparisonOperator::Equal
    } else {
        ComparisonOperator::LessThan
    };
    let left = if corruption == "nullable-left" {
        maybe
    } else {
        left
    };
    let result = if corruption == "int-result" {
        int
    } else {
        boolean
    };
    append(
        function,
        entry,
        Operation::StringCompare {
            operator,
            left,
            right,
        },
        vec![EntityType::Value(result)],
        &origin,
    );
    function
        .set_terminator(entry, TerminatorKind::Abort, origin)
        .unwrap();
    program
}

#[test]
fn string_compare_verifier_rejects_nullable_views_equality_and_non_boolean_results() {
    assert_eq!(verify_program(&order_program("")), Ok(()));
    for corruption in ["equal-operator", "nullable-left", "int-result"] {
        let errors = verify_program(&order_program(corruption)).expect_err(corruption);
        assert!(
            errors
                .errors
                .iter()
                .any(|error| matches!(error.kind, VerifyErrorKind::OperationContract { .. })),
            "{corruption}: {errors:?}"
        );
    }
}
