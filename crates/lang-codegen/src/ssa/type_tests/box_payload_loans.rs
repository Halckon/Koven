//! Box payload loans retain their parent and do not accept another owner representation.
use super::shared_owner_operation_tests::{append, origin};
use crate::ssa::{
    model::{EntityId, EntityType, LoanKind, Operation, Program, TerminatorKind},
    verify::{VerifyErrorKind, VerifyLocation, verify_program},
};

#[test]
fn box_payload_loan_requires_an_active_parent_until_child_end() {
    for end_at in [0, 1, 2] {
        let origin = origin();
        let mut program = Program::default();
        let module_id = program.add_module("borrowed-box");
        let module = program.module_mut(module_id).unwrap();
        let payload = module.add_aggregate_type("Payload", vec![]).unwrap();
        let owner = module.declare_box_owner("Box").unwrap();
        module.define_heap_owner(owner, payload).unwrap();
        let function_id = module
            .add_function("borrowed", vec![], origin.clone())
            .unwrap();
        let function = module.function_mut(function_id).unwrap();
        let entry = function
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: owner,
                }],
                origin.clone(),
            )
            .unwrap();
        let EntityId::Loan(parent) = function.block(entry).unwrap().parameters[0] else {
            panic!("expected shared owner parameter");
        };
        let mut parent_end = None;
        if end_at == 0 {
            parent_end = Some(
                append(
                    function,
                    entry,
                    Operation::BorrowEnd { loan: parent },
                    vec![],
                    &origin,
                )
                .0,
            );
        }
        let (projection, results) = append(
            function,
            entry,
            Operation::SharedHeapPayloadLoan { source: parent },
            vec![EntityType::Loan {
                kind: LoanKind::Shared,
                target: payload,
            }],
            &origin,
        );
        let EntityId::Loan(child) = results[0] else {
            panic!("expected payload loan");
        };
        if end_at == 1 {
            parent_end = Some(
                append(
                    function,
                    entry,
                    Operation::BorrowEnd { loan: parent },
                    vec![],
                    &origin,
                )
                .0,
            );
        }
        append(
            function,
            entry,
            Operation::BorrowEnd { loan: child },
            vec![],
            &origin,
        );
        if end_at == 2 {
            append(
                function,
                entry,
                Operation::BorrowEnd { loan: parent },
                vec![],
                &origin,
            );
        }
        function
            .set_terminator(entry, TerminatorKind::Return { values: vec![] }, origin)
            .unwrap();
        if end_at == 2 {
            verify_program(&program).expect("end the payload before its source slot");
        } else {
            let errors = verify_program(&program)
                .expect_err("invalid loan dependency")
                .errors;
            let (instruction, kind) = if end_at == 0 {
                (projection, VerifyErrorKind::LoanInactive { loan: parent })
            } else {
                (
                    parent_end.unwrap(),
                    VerifyErrorKind::LoanDependencyActive {
                        parent,
                        dependent: child,
                    },
                )
            };
            assert!(errors.iter().any(|err| {
                err.location == VerifyLocation::Instruction(instruction) && err.kind == kind
            }));
        }
    }
}

#[test]
fn box_payload_loan_requires_exact_box_representation_shared_source_and_payload() {
    for (source_kind, wrong_payload) in [(0, false), (1, false), (2, false), (3, false), (0, true)]
    {
        let origin = origin();
        let mut program = Program::default();
        let module_id = program.add_module("box-projection");
        let module = program.module_mut(module_id).unwrap();
        let payload = module.add_aggregate_type("Payload", vec![]).unwrap();
        let same_layout = module.add_aggregate_type("Other", vec![]).unwrap();
        let (owner, kind) = match source_kind {
            0 | 3 => {
                let owner = module.declare_box_owner("ArbitraryName").unwrap();
                module.define_heap_owner(owner, payload).unwrap();
                let kind = if source_kind == 3 {
                    LoanKind::Exclusive
                } else {
                    LoanKind::Shared
                };
                (owner, kind)
            }
            1 => {
                let owner = module.declare_heap_owner("Box#u42").unwrap();
                module.define_heap_owner(owner, payload).unwrap();
                (owner, LoanKind::Shared)
            }
            _ => {
                let owner = module.declare_shared_owner("Rc").unwrap();
                module.define_shared_owner(owner, payload).unwrap();
                (owner, LoanKind::Shared)
            }
        };
        let id = module
            .add_function("borrow", vec![], origin.clone())
            .unwrap();
        let function = module.function_mut(id).unwrap();
        let entry = function
            .add_block(
                vec![EntityType::Loan {
                    kind,
                    target: owner,
                }],
                origin.clone(),
            )
            .unwrap();
        let EntityId::Loan(parent) = function.block(entry).unwrap().parameters[0] else {
            panic!("expected handle slot loan");
        };
        let (projection, results) = append(
            function,
            entry,
            Operation::SharedHeapPayloadLoan { source: parent },
            vec![EntityType::Loan {
                kind: LoanKind::Shared,
                target: if wrong_payload { same_layout } else { payload },
            }],
            &origin,
        );
        let EntityId::Loan(child) = results[0] else {
            panic!("expected payload loan")
        };
        append(
            function,
            entry,
            Operation::BorrowEnd { loan: child },
            vec![],
            &origin,
        );
        append(
            function,
            entry,
            Operation::BorrowEnd { loan: parent },
            vec![],
            &origin,
        );
        function
            .set_terminator(entry, TerminatorKind::Return { values: vec![] }, origin)
            .unwrap();
        if source_kind == 0 && !wrong_payload {
            verify_program(&program).expect("only exact, shared Box projections are admitted");
        } else {
            let errors = verify_program(&program)
                .expect_err("invalid Box projection")
                .errors;
            assert!(errors.iter().any(|err| {
                err.location == VerifyLocation::Instruction(projection)
                    && matches!(err.kind, VerifyErrorKind::OperationContract { .. })
            }));
        }
    }
}
