//! Shared tagged payload loans require the exact case guard on its true edge.

use super::*;

#[test]
fn shared_tagged_payload_requires_exact_case_and_true_edge() {
    for kind in [
        crate::ssa::model::LoanKind::Shared,
        crate::ssa::model::LoanKind::Exclusive,
    ] {
        for (guard_variant, on_true, valid) in
            [(0, true, true), (1, true, false), (0, false, false)]
        {
            let origin = origin();
            let mut program = Program::default();
            let module_id = program.add_module("borrowed_tagged");
            let module = program.module_mut(module_id).unwrap();
            let int = module.intern_type(SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            });
            let boolean = module.intern_type(SsaTypeKind::Boolean);
            let payload = module
                .add_aggregate_type("First.payload", vec![int])
                .unwrap();
            let other = module
                .add_aggregate_type("Second.payload", vec![int])
                .unwrap();
            let tagged = module
                .add_tagged_union_type("Cases", vec![payload, other])
                .unwrap();
            let id = module
                .add_function("inspect_case", vec![], origin.clone())
                .unwrap();
            let function = module.function_mut(id).unwrap();
            let input_loan = |target| EntityType::Loan { kind, target };
            let shared = |target| EntityType::Loan {
                kind: crate::ssa::model::LoanKind::Shared,
                target,
            };
            let guard = function
                .add_block(vec![input_loan(tagged)], origin.clone())
                .unwrap();
            let project = function
                .add_block(vec![input_loan(tagged)], origin.clone())
                .unwrap();
            let skip = function
                .add_block(vec![input_loan(tagged)], origin.clone())
                .unwrap();
            let loan = |block| {
                let EntityId::Loan(loan) = function.block(block).unwrap().parameters[0] else {
                    panic!("expected loan block parameter")
                };
                loan
            };
            let guard_loan = loan(guard);
            let project_loan = loan(project);
            let skip_loan = loan(skip);
            let tag = value(
                append(
                    function,
                    guard,
                    Operation::BorrowedTaggedDiscriminant { source: guard_loan },
                    vec![EntityType::Value(int)],
                    &origin,
                )
                .1[0],
            );
            let expected = value(
                append(
                    function,
                    guard,
                    Operation::Constant(crate::ssa::model::ScalarConstant::Integer(guard_variant)),
                    vec![EntityType::Value(int)],
                    &origin,
                )
                .1[0],
            );
            let condition = value(
                append(
                    function,
                    guard,
                    Operation::Compare {
                        operator: crate::ssa::model::ComparisonOperator::Equal,
                        left: tag,
                        right: expected,
                    },
                    vec![EntityType::Value(boolean)],
                    &origin,
                )
                .1[0],
            );
            let edge = |target| crate::ssa::model::Edge {
                target,
                arguments: vec![EntityId::Loan(guard_loan)],
            };
            function
                .set_terminator(
                    guard,
                    TerminatorKind::Conditional {
                        condition,
                        when_true: edge(if on_true { project } else { skip }),
                        when_false: edge(if on_true { skip } else { project }),
                    },
                    origin.clone(),
                )
                .unwrap();
            let (derive, results) = append(
                function,
                project,
                Operation::SharedTaggedPayloadLoan {
                    base: project_loan,
                    variant: 0,
                },
                vec![shared(payload)],
                &origin,
            );
            let EntityId::Loan(child) = results[0] else {
                panic!("expected derived loan")
            };
            append(
                function,
                project,
                Operation::BorrowEnd { loan: child },
                vec![],
                &origin,
            );
            for (block, loan) in [(project, project_loan), (skip, skip_loan)] {
                append(
                    function,
                    block,
                    Operation::BorrowEnd { loan },
                    vec![],
                    &origin,
                );
                terminate(function, block, &origin);
            }
            if valid {
                verify_program(&program).expect("exact source and true case edge must verify");
            } else {
                assert!(has_error_at(&errors(&program), derive, |kind| matches!(
                    kind,
                    VerifyErrorKind::OperationContract {
                        reason: "shared tagged payload requires the exact true discriminant edge"
                    }
                )));
            }
        }
    }
}
